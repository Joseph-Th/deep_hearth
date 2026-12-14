//! Built-in finite mechanical, electrical, and thermal energy-storage definitions.

use crate::core::quantity::{Energy, Mass, Power};
use crate::energy::{
    CombustionProfile, EnergyCarrier, EnergyRegistry, EnergyStoreDefinition,
    EnergyStoreDefinitionId, EnergyStoreUpgradeProfile,
};
use crate::material::{CommodityKey, MaterialAssemblyProfile, MaterialInputSpec};

use super::capabilities::CAPABILITY_COOKING_POWER;
use super::crafted_parts::{
    COPPER_ELECTRICAL_WINDING_MASS, COPPER_REINFORCEMENT_MASS, STONE_FLYWHEEL_MASS,
    TIMBER_FLYWHEEL_MASS,
};
use super::materials::{
    FORM_BOARD, FORM_CHIP, FORM_ELECTRICAL_WINDING, FORM_FLYWHEEL, FORM_HANDLE, FORM_LOG,
    FORM_LUMP, FORM_PACKED_CLAY_BINDER, FORM_REINFORCEMENT, MATERIAL_CLAY, MATERIAL_COPPER,
    MATERIAL_STONE, MATERIAL_WOOD,
};

pub const ENERGY_MECHANICAL_SMALL_DRIVE: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(1);
pub const ENERGY_MECHANICAL_LARGE_DRIVE: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(2);
pub const ENERGY_ELECTRICAL_BUFFER: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(3);
pub const ENERGY_THERMAL_SINK: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(4);
pub const ENERGY_STONE_FLYWHEEL_DRIVE: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(5);
pub const ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(6);
pub const ENERGY_PAIRED_STONE_FLYWHEEL_DRIVE: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(7);
pub const ENERGY_TIMBER_FLYWHEEL_DRIVE: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(8);
pub const ENERGY_TIMBER_FRAME_FLYWHEEL_BANK: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(9);
pub const ENERGY_COPPER_PLATE_ELECTRICAL_BUFFER: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(10);
pub const ENERGY_STONE_THERMAL_SINK: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(11);
pub const ENERGY_COPPER_RACK_ELECTRICAL_BUFFER: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(12);
pub const ENERGY_COPPER_BANDED_STONE_THERMAL_SINK: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(13);
pub const ENERGY_STONE_RING_CAMPFIRE: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(14);
pub const ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(15);
pub const ENERGY_STONE_PIT_KILN_HEARTH: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(16);
pub const ENERGY_STONE_CERAMIC_COOLING_BED: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(17);
pub const ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(18);
pub const ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(19);
pub const ENERGY_BULK_STONE_COOLING_BANK: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(20);
pub const ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER: EnergyStoreDefinitionId =
    EnergyStoreDefinitionId::new(21);

pub const ENERGY_STONE_LINED_HEARTH: EnergyStoreDefinitionId = EnergyStoreDefinitionId::new(22);

pub const CAMPFIRE_FUEL_MASS: Mass = Mass::from_milligrams(1_000_000);
/// Usable thermal energy from one kilogram-scale primitive wood charge.
///
/// Keep this below dry-wood gross heat while leaving enough real burn runway that a campfire is
/// sustained camp infrastructure rather than a sub-twenty-minute recovery consumable.
pub const CAMPFIRE_FUEL_THERMAL_ENERGY: Energy = Energy::from_nanojoules(12_000_000_000_000_000);
/// A half-kilogram of loose woodworking chips is useful kindling/fuel, but has a lower
/// recovered heat budget than the same dry timber mass of intact logs.
pub const CAMPFIRE_CHIP_FUEL_MASS: Mass = Mass::from_milligrams(500_000);
pub const CAMPFIRE_CHIP_FUEL_THERMAL_ENERGY: Energy =
    Energy::from_nanojoules(5_000_000_000_000_000);
/// Half-kilogram charges of shaped timber retain useful wood heat. Recovered
/// boards can warm a camp instead of being trapped as construction stock.
pub const CAMPFIRE_BOARD_FUEL_MASS: Mass = Mass::from_milligrams(500_000);
pub const CAMPFIRE_BOARD_FUEL_THERMAL_ENERGY: Energy =
    Energy::from_nanojoules(6_000_000_000_000_000);

const WORKSHOP_ELECTRICAL_BUFFER_CAPACITY: Energy = Energy::from_nanojoules(25_000_000_000_000_000);
const WORKSHOP_ELECTRICAL_BUFFER_TRANSFER_POWER: Power = Power::from_microwatts(1_000_000_000_000);
const WORKSHOP_THERMAL_SINK_CAPACITY: Energy = Energy::from_nanojoules(20_000_000_000_000_000);
const WORKSHOP_THERMAL_SINK_INPUT_POWER: Power = Power::from_microwatts(1_000_000_000_000);
const WORKSHOP_THERMAL_SINK_PASSIVE_DISSIPATION_POWER: Power =
    Power::from_microwatts(100_000_000_000);
/// Low but nonzero bearing/windage loss keeps the crude flywheel a short-term work buffer rather
/// than a long-duration battery.
const STONE_FLYWHEEL_PASSIVE_DISSIPATION_POWER: Power = Power::from_microwatts(1_000_000);
const PAIRED_STONE_FLYWHEEL_PASSIVE_DISSIPATION_POWER: Power = Power::from_microwatts(2_000_000);
const TIMBER_FLYWHEEL_PASSIVE_DISSIPATION_POWER: Power = Power::from_microwatts(500_000);
const TIMBER_FRAME_FLYWHEEL_BANK_PASSIVE_DISSIPATION_POWER: Power =
    Power::from_microwatts(10_000_000);

pub(crate) fn build_energy_registry() -> EnergyRegistry {
    EnergyRegistry::new([
        // A low-tech stone slab stores the sensible heat withdrawn from kiln ware.
        // Passive rejection makes repeat batches compete for real cooling headroom.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_STONE_CERAMIC_COOLING_BED,
            "stone ceramic cooling bed",
            EnergyCarrier::Thermal,
            Energy::from_nanojoules(6_000_000_000_000_000),
            Power::from_microwatts(50_000_000_000),
            Power::ZERO,
        )
        .with_passive_dissipation_power(Power::from_microwatts(1_000_000_000))
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(1_000_000),
        )])),
        // The covered kiln has a bounded thermal extraction port. Its ordinary
        // passive loss also warms nearby air; that heat is not available for
        // firing or recovered as work energy.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_STONE_PIT_KILN_HEARTH,
            "fueled stone pit-kiln hearth",
            EnergyCarrier::Thermal,
            Energy::from_nanojoules(24_000_000_000_000_000),
            Power::ZERO,
            Power::from_microwatts(10_000_000_000),
        )
        .with_combustion_profile(CombustionProfile::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
            CAMPFIRE_FUEL_MASS,
            CAMPFIRE_FUEL_THERMAL_ENERGY,
        ))
        .with_alternative_combustion_profile(CombustionProfile::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
            CAMPFIRE_CHIP_FUEL_MASS,
            CAMPFIRE_CHIP_FUEL_THERMAL_ENERGY,
        ))
        .with_alternative_combustion_profile(CombustionProfile::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
            CAMPFIRE_BOARD_FUEL_MASS,
            CAMPFIRE_BOARD_FUEL_THERMAL_ENERGY,
        ))
        .with_passive_dissipation_power(Power::from_microwatts(3_000_000_000))
        .with_local_warmth_source()
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(2_000_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_CLAY, FORM_PACKED_CLAY_BINDER),
                Mass::from_milligrams(500_000),
            ),
        ])),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_MECHANICAL_SMALL_DRIVE,
            "small mechanical drive",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(200_000_000_000_000),
            Power::from_microwatts(50_000_000),
            Power::from_microwatts(1_000_000_000),
        ),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_MECHANICAL_LARGE_DRIVE,
            "upgraded mechanical drive",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(400_000_000_000_000),
            Power::from_microwatts(500_000_000),
            Power::from_microwatts(20_000_000_000),
        ),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_ELECTRICAL_BUFFER,
            "workshop electrical buffer",
            EnergyCarrier::Electrical,
            WORKSHOP_ELECTRICAL_BUFFER_CAPACITY,
            WORKSHOP_ELECTRICAL_BUFFER_TRANSFER_POWER,
            WORKSHOP_ELECTRICAL_BUFFER_TRANSFER_POWER,
        ),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_THERMAL_SINK,
            "workshop thermal sink",
            EnergyCarrier::Thermal,
            WORKSHOP_THERMAL_SINK_CAPACITY,
            WORKSHOP_THERMAL_SINK_INPUT_POWER,
            Power::ZERO,
        )
        .with_passive_dissipation_power(WORKSHOP_THERMAL_SINK_PASSIVE_DISSIPATION_POWER),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_STONE_FLYWHEEL_DRIVE,
            "stone flywheel accumulator",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(500_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(500_000_000),
        )
        .with_passive_dissipation_power(STONE_FLYWHEEL_PASSIVE_DISSIPATION_POWER)
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                STONE_FLYWHEEL_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(200_000),
            ),
        ])),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_TIMBER_FLYWHEEL_DRIVE,
            "timber flywheel accumulator",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(300_000_000_000),
            Power::from_microwatts(100_000_000),
            Power::from_microwatts(250_000_000),
        )
        .with_passive_dissipation_power(TIMBER_FLYWHEEL_PASSIVE_DISSIPATION_POWER)
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_FLYWHEEL),
                TIMBER_FLYWHEEL_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(200_000),
            ),
        ])),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_COPPER_BANDED_STONE_FLYWHEEL_DRIVE,
            "copper-banded stone flywheel accumulator",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(750_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(500_000_000),
        )
        .with_passive_dissipation_power(STONE_FLYWHEEL_PASSIVE_DISSIPATION_POWER)
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                STONE_FLYWHEEL_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                COPPER_REINFORCEMENT_MASS,
            ),
        ]))
        .with_upgrade_profile(EnergyStoreUpgradeProfile::new(
            ENERGY_STONE_FLYWHEEL_DRIVE,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                COPPER_REINFORCEMENT_MASS,
            )]),
        )),
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_PAIRED_STONE_FLYWHEEL_DRIVE,
            "paired stone flywheel accumulator",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(1_000_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(500_000_000),
        )
        .with_passive_dissipation_power(PAIRED_STONE_FLYWHEEL_PASSIVE_DISSIPATION_POWER)
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                Mass::from_milligrams(
                    STONE_FLYWHEEL_MASS
                        .milligrams()
                        .checked_mul(2)
                        .unwrap_or_else(|| panic!("paired stone flywheel mass overflows")),
                ),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(400_000),
            ),
        ]))
        .with_upgrade_profile(EnergyStoreUpgradeProfile::new(
            ENERGY_STONE_FLYWHEEL_DRIVE,
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                    STONE_FLYWHEEL_MASS,
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                    Mass::from_milligrams(200_000),
                ),
            ]),
        )),
        // The bank scales primitive flywheel storage through more stone, framing, and shafting
        // without introducing a new material tier. Passive drag keeps it a workshop work buffer
        // rather than long-duration storage.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_TIMBER_FRAME_FLYWHEEL_BANK,
            "timber-framed stone flywheel bank",
            EnergyCarrier::Mechanical,
            Energy::from_nanojoules(5_000_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(500_000_000),
        )
        .with_passive_dissipation_power(TIMBER_FRAME_FLYWHEEL_BANK_PASSIVE_DISSIPATION_POWER)
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                Mass::from_milligrams(
                    STONE_FLYWHEEL_MASS
                        .milligrams()
                        .checked_mul(10)
                        .unwrap_or_else(|| panic!("flywheel bank stone mass overflows")),
                ),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(3_200_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                Mass::from_milligrams(800_000),
            ),
        ]))
        .with_upgrade_profile(EnergyStoreUpgradeProfile::new(
            ENERGY_PAIRED_STONE_FLYWHEEL_DRIVE,
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, FORM_FLYWHEEL),
                    Mass::from_milligrams(
                        STONE_FLYWHEEL_MASS
                            .milligrams()
                            .checked_mul(8)
                            .unwrap_or_else(|| {
                                panic!("flywheel-bank upgrade stone mass overflows")
                            }),
                    ),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                    Mass::from_milligrams(3_200_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_WOOD, FORM_HANDLE),
                    Mass::from_milligrams(400_000),
                ),
            ]),
        )),
        // This is a small workshop buffer, not industrial storage. It supports a primitive melt
        // while repeated casting still requires repeated finite charging.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_COPPER_PLATE_ELECTRICAL_BUFFER,
            "copper-plate electrical buffer",
            EnergyCarrier::Electrical,
            Energy::from_nanojoules(15_000_000_000_000),
            Power::from_microwatts(100_000_000),
            Power::from_microwatts(100_000_000),
        )
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(80_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
        ])),
        // The stone sink provides finite thermal headroom for a larger cast while its pickup rate
        // and passive rejection keep repeated casting constrained by real heat accumulation.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_STONE_THERMAL_SINK,
            "stone foundry heat sink",
            EnergyCarrier::Thermal,
            Energy::from_nanojoules(50_000_000_000_000),
            Power::from_microwatts(200_000_000),
            Power::ZERO,
        )
        .with_passive_dissipation_power(Power::from_microwatts(20_000_000))
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(4_000_000),
        )])),
        // A single recovered winding adds inductive buffering and better transfer capacity to
        // the same copper-plate base. One settlement cast can fund this useful intermediate
        // upgrade without requiring the 240 g of extra copper used by the larger rack.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER,
            "copper-wound workshop electrical buffer",
            EnergyCarrier::Electrical,
            Energy::from_nanojoules(30_000_000_000_000),
            Power::from_microwatts(125_000_000),
            Power::from_microwatts(150_000_000),
        )
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(80_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                COPPER_ELECTRICAL_WINDING_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(1_600_000),
            ),
        ]))
        .with_upgrade_profile(EnergyStoreUpgradeProfile::new(
            ENERGY_COPPER_PLATE_ELECTRICAL_BUFFER,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                COPPER_ELECTRICAL_WINDING_MASS,
            )]),
        )),
        // Parallel copper plates and a purpose-made winding support settlement foundry batches
        // while transfer limits keep charging and melting visible player-time costs.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_COPPER_RACK_ELECTRICAL_BUFFER,
            "copper-rack electrical buffer",
            EnergyCarrier::Electrical,
            Energy::from_nanojoules(60_000_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(300_000_000),
        )
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(320_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                COPPER_ELECTRICAL_WINDING_MASS,
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(4_800_000),
            ),
        ]))
        .with_upgrade_profile(
            EnergyStoreUpgradeProfile::new(
                ENERGY_COPPER_WOUND_ELECTRICAL_BUFFER,
                MaterialAssemblyProfile::new(vec![
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                        Mass::from_milligrams(240_000),
                    ),
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                        Mass::from_milligrams(3_200_000),
                    ),
                ]),
            )
            .with_retained_charge(),
        ),
        // Two full copper racks share the existing 300 W discharge port. Their
        // doubled finite capacity can hold one balanced galena/iron charge's
        // reaction budget without granting industrial transfer power.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER,
            "double-rack electrical buffer",
            EnergyCarrier::Electrical,
            Energy::from_nanojoules(120_000_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(300_000_000),
        )
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(640_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(2 * COPPER_ELECTRICAL_WINDING_MASS.milligrams()),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(9_600_000),
            ),
        ]))
        .with_upgrade_profile(
            EnergyStoreUpgradeProfile::new(
                ENERGY_COPPER_RACK_ELECTRICAL_BUFFER,
                MaterialAssemblyProfile::new(vec![
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                        Mass::from_milligrams(320_000),
                    ),
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                        COPPER_ELECTRICAL_WINDING_MASS,
                    ),
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                        Mass::from_milligrams(4_800_000),
                    ),
                ]),
            )
            .with_retained_charge(),
        ),
        // Four material-backed racks, same transfer port: capacity rather than free power.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER,
            "quad-rack electrical buffer",
            EnergyCarrier::Electrical,
            Energy::from_nanojoules(240_000_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(300_000_000),
        )
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(1_280_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(4 * COPPER_ELECTRICAL_WINDING_MASS.milligrams()),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(19_200_000),
            ),
        ]))
        .with_upgrade_profile(
            EnergyStoreUpgradeProfile::new(
                ENERGY_DOUBLE_COPPER_RACK_ELECTRICAL_BUFFER,
                MaterialAssemblyProfile::new(vec![
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                        Mass::from_milligrams(640_000),
                    ),
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                        Mass::from_milligrams(2 * COPPER_ELECTRICAL_WINDING_MASS.milligrams()),
                    ),
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                        Mass::from_milligrams(9_600_000),
                    ),
                ]),
            )
            .with_retained_charge(),
        ),
        // Four quad racks with a higher-current discharge manifold. Charging
        // remains constrained by the existing low-power generation port.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_BANKED_COPPER_RACK_ELECTRICAL_BUFFER,
            "sixteen-rack electrical buffer",
            EnergyCarrier::Electrical,
            Energy::from_nanojoules(960_000_000_000_000),
            Power::from_microwatts(150_000_000),
            Power::from_microwatts(1_200_000_000),
        )
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(5_120_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                Mass::from_milligrams(16 * COPPER_ELECTRICAL_WINDING_MASS.milligrams()),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                Mass::from_milligrams(76_800_000),
            ),
        ]))
        .with_upgrade_profile(
            EnergyStoreUpgradeProfile::new(
                ENERGY_QUAD_COPPER_RACK_ELECTRICAL_BUFFER,
                MaterialAssemblyProfile::new(vec![
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                        Mass::from_milligrams(3_840_000),
                    ),
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_COPPER, FORM_ELECTRICAL_WINDING),
                        Mass::from_milligrams(12 * COPPER_ELECTRICAL_WINDING_MASS.milligrams()),
                    ),
                    MaterialInputSpec::pure(
                        CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
                        Mass::from_milligrams(57_600_000),
                    ),
                ]),
            )
            .with_retained_charge(),
        ),
        // Added thermal mass and copper banding increase reservoir headroom and heat pickup without
        // creating a generic heat-transfer network. Unchanged passive loss preserves a recovery
        // interval under sustained casting instead of deleting waste energy.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_COPPER_BANDED_STONE_THERMAL_SINK,
            "copper-banded stone foundry heat sink",
            EnergyCarrier::Thermal,
            Energy::from_nanojoules(200_000_000_000_000),
            Power::from_microwatts(400_000_000),
            Power::ZERO,
        )
        .with_passive_dissipation_power(Power::from_microwatts(20_000_000))
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(16_000_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(80_000),
            ),
        ]))
        .with_upgrade_profile(EnergyStoreUpgradeProfile::new(
            ENERGY_STONE_THERMAL_SINK,
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                    Mass::from_milligrams(12_000_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                    Mass::from_milligrams(80_000),
                ),
            ]),
        )),
        // Bulk stone and copper contact stock provide workshop-scale headroom
        // without the fixture workshop sink's megawatt port. Assembly requires
        // staged custody, not a portable inventory.
        EnergyStoreDefinition::new_with_transfer_limits(
            ENERGY_BULK_STONE_COOLING_BANK,
            "bulk stone foundry cooling bank",
            EnergyCarrier::Thermal,
            Energy::from_nanojoules(20_000_000_000_000_000),
            Power::from_microwatts(100_000_000_000),
            Power::ZERO,
        )
        .with_passive_dissipation_power(Power::from_microwatts(2_000_000_000))
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(160_000_000),
            ),
            MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                Mass::from_milligrams(800_000),
            ),
        ]))
        .with_upgrade_profile(EnergyStoreUpgradeProfile::new(
            ENERGY_COPPER_BANDED_STONE_THERMAL_SINK,
            MaterialAssemblyProfile::new(vec![
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                    Mass::from_milligrams(144_000_000),
                ),
                MaterialInputSpec::pure(
                    CommodityKey::new(MATERIAL_COPPER, FORM_REINFORCEMENT),
                    Mass::from_milligrams(720_000),
                ),
            ]),
        )),
        // A larger fixed fuel bed buys an overnight burn, not increased heat
        // output. Fuel charges and construction consume the same finite stock.
        EnergyStoreDefinition::new_combustion_store(
            ENERGY_STONE_LINED_HEARTH,
            "stone-lined overnight hearth",
            Energy::from_nanojoules(96_000_000_000_000_000),
            Power::from_microwatts(3_000_000_000),
            CombustionProfile::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
                Mass::from_milligrams(4_000_000),
                Energy::from_nanojoules(4 * CAMPFIRE_FUEL_THERMAL_ENERGY.nanojoules()),
            ),
        )
        .with_alternative_combustion_profile(CombustionProfile::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
            CAMPFIRE_CHIP_FUEL_MASS,
            CAMPFIRE_CHIP_FUEL_THERMAL_ENERGY,
        ))
        .with_alternative_combustion_profile(CombustionProfile::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
            CAMPFIRE_BOARD_FUEL_MASS,
            CAMPFIRE_BOARD_FUEL_THERMAL_ENERGY,
        ))
        .with_local_warmth_source()
        .with_restricted_thermal_output(
            Power::from_microwatts(250_000_000),
            CAPABILITY_COOKING_POWER,
        )
        .with_local_light_source(7)
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(8_000_000),
        )]))
        .with_upgrade_profile(EnergyStoreUpgradeProfile::new(
            ENERGY_STONE_RING_CAMPFIRE,
            MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
                CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
                Mass::from_milligrams(7_000_000),
            )]),
        )),
        EnergyStoreDefinition::new_combustion_store(
            ENERGY_STONE_RING_CAMPFIRE,
            "stone-ring campfire",
            Energy::from_nanojoules(24_000_000_000_000_000),
            Power::from_microwatts(3_000_000_000),
            CombustionProfile::new(
                CommodityKey::new(MATERIAL_WOOD, FORM_LOG),
                CAMPFIRE_FUEL_MASS,
                CAMPFIRE_FUEL_THERMAL_ENERGY,
            ),
        )
        .with_alternative_combustion_profile(CombustionProfile::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_CHIP),
            CAMPFIRE_CHIP_FUEL_MASS,
            CAMPFIRE_CHIP_FUEL_THERMAL_ENERGY,
        ))
        .with_alternative_combustion_profile(CombustionProfile::new(
            CommodityKey::new(MATERIAL_WOOD, FORM_BOARD),
            CAMPFIRE_BOARD_FUEL_MASS,
            CAMPFIRE_BOARD_FUEL_THERMAL_ENERGY,
        ))
        .with_local_warmth_source()
        .with_restricted_thermal_output(
            Power::from_microwatts(250_000_000),
            CAPABILITY_COOKING_POWER,
        )
        .with_local_light_source(7)
        .with_assembly_profile(MaterialAssemblyProfile::new(vec![MaterialInputSpec::pure(
            CommodityKey::new(MATERIAL_STONE, FORM_LUMP),
            Mass::from_milligrams(1_000_000),
        )])),
    ])
}
