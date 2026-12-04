//! Immutable block and block-state definitions used by authoritative world cells.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::core::quantity::{Mass, Pressure, Temperature};
use crate::material::{
    CommodityKey, CompositionComponent, MaterialComposition, MaterialFormCohesion, MaterialId,
    MaterialLotSpec, MaterialPhase, MaterialRegistry,
};
use crate::texture::{BlockAppearanceId, TextureRegistry};

use super::state::SECTION_CELL_COUNT;

/// Stable authored identifier for one block behavior/material definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlockDefinitionId(u16);

impl BlockDefinitionId {
    pub const AIR: Self = Self(1);

    #[must_use]
    pub const fn new(value: u16) -> Self {
        assert!(value != 0, "block definition id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

/// Stable authored identifier for one complete block-state variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct BlockStateId(u16);

impl BlockStateId {
    pub const AIR: Self = Self(1);

    /// Natural soil or bedrock, excluding constructed and mineral blocks.
    #[must_use]
    pub fn is_natural_ground(self) -> bool {
        matches!(
            self,
            crate::content::BLOCK_STATE_STONE | crate::content::BLOCK_STATE_SOIL
        )
    }

    #[must_use]
    pub const fn new(value: u16) -> Self {
        assert!(value != 0, "block state id must be nonzero");
        Self(value)
    }

    #[must_use]
    pub const fn value(self) -> u16 {
        self.0
    }
}

/// Coarse authoritative collision shape. Rich partial shapes can extend this enum without changing
/// the compact state identity stored in chunks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum BlockCollisionShape {
    Empty,
    FullCube,
}

/// Authored material result and physical resistance for excavating one world cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockExcavationDefinition {
    hardness: Pressure,
    fragmented_commodity: CommodityKey,
    temperature: Temperature,
    gangue: Option<(MaterialId, u32)>,
}

impl BlockExcavationDefinition {
    #[must_use]
    pub fn new(
        hardness: Pressure,
        fragmented_commodity: CommodityKey,
        temperature: Temperature,
    ) -> Self {
        assert!(
            !hardness.is_zero(),
            "excavatable block hardness must be nonzero"
        );
        Self {
            hardness,
            fragmented_commodity,
            temperature,
            gangue: None,
        }
    }

    /// Homogeneous non-target rock fraction, by mass in parts per million.
    #[must_use]
    pub fn with_gangue(mut self, material: MaterialId, fraction_ppm: u32) -> Self {
        assert_ne!(material, self.fragmented_commodity.material());
        assert!((1..1_000_000).contains(&fraction_ppm));
        self.gangue = Some((material, fraction_ppm));
        self
    }

    #[must_use]
    pub const fn gangue(self) -> Option<(MaterialId, u32)> {
        self.gangue
    }

    /// The compact block state owns its grade; every excavated milligram retains it.
    #[must_use]
    pub fn composition(self) -> MaterialComposition {
        match self.gangue {
            Some((material, fraction_ppm)) => MaterialComposition::new(vec![
                CompositionComponent::new(
                    self.fragmented_commodity.material(),
                    1_000_000 - fraction_ppm,
                ),
                CompositionComponent::new(material, fraction_ppm),
            ])
            .expect("authored ore grade must have normalized composition"),
            None => MaterialComposition::pure(self.fragmented_commodity.material()),
        }
    }

    /// Single source of fragment identity for both admission and delayed completion.
    #[must_use]
    pub fn fragmented_lot(self, mass: Mass) -> MaterialLotSpec {
        MaterialLotSpec::with_composition(
            self.fragmented_commodity,
            mass,
            self.temperature,
            self.composition(),
        )
        .expect("authored block grade must produce a valid excavated material lot")
    }

    #[must_use]
    pub const fn hardness(self) -> Pressure {
        self.hardness
    }

    #[must_use]
    pub const fn fragmented_commodity(self) -> CommodityKey {
        self.fragmented_commodity
    }

    #[must_use]
    pub const fn temperature(self) -> Temperature {
        self.temperature
    }
}

/// Immutable default physical facts shared by every state of one block definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockPhysicalDefinition {
    commodity: Option<CommodityKey>,
    represented_mass: Mass,
    material_fill_fraction_ppm: u32,
    collision: BlockCollisionShape,
    opaque: bool,
    excavation: Option<BlockExcavationDefinition>,
}

impl BlockPhysicalDefinition {
    #[must_use]
    pub fn new(
        commodity: Option<CommodityKey>,
        represented_mass: Mass,
        collision: BlockCollisionShape,
        opaque: bool,
    ) -> Self {
        assert_eq!(
            commodity.is_some(),
            !represented_mass.is_zero(),
            "material-backed blocks must represent positive mass and massless blocks must not claim a commodity"
        );
        if opaque {
            assert_ne!(
                collision,
                BlockCollisionShape::Empty,
                "opaque block physics must have physical collision"
            );
        }
        Self {
            commodity,
            represented_mass,
            material_fill_fraction_ppm: 1_000_000,
            collision,
            opaque,
            excavation: None,
        }
    }

    #[must_use]
    pub fn with_excavation(mut self, excavation: BlockExcavationDefinition) -> Self {
        assert!(
            self.commodity.is_some(),
            "massless block cannot author excavation output"
        );
        self.excavation = Some(excavation);
        self
    }

    /// The collision envelope may be full-size even when most of its volume is hollow.
    /// Full-cube mass still must equal material density times this occupied fraction.
    #[must_use]
    pub fn with_material_fill_fraction(mut self, fraction_ppm: u32) -> Self {
        assert!(
            (1..=1_000_000).contains(&fraction_ppm),
            "block material fill fraction must be positive and at most one million ppm"
        );
        assert!(
            self.commodity.is_some() && self.collision == BlockCollisionShape::FullCube,
            "hollow material fraction requires a material-backed full-cube collision envelope"
        );
        self.material_fill_fraction_ppm = fraction_ppm;
        self
    }

    #[must_use]
    pub const fn material_fill_fraction_ppm(self) -> u32 {
        self.material_fill_fraction_ppm
    }

    #[must_use]
    pub const fn commodity(self) -> Option<CommodityKey> {
        self.commodity
    }

    #[must_use]
    pub const fn represented_mass(self) -> Mass {
        self.represented_mass
    }

    #[must_use]
    pub const fn collision(self) -> BlockCollisionShape {
        self.collision
    }

    #[must_use]
    pub const fn is_opaque(self) -> bool {
        self.opaque
    }

    #[must_use]
    pub const fn excavation(self) -> Option<BlockExcavationDefinition> {
        self.excavation
    }
}

/// Material mass of a fully occupied one-cubic-metre mixed-mineral voxel.
///
/// Ore grade is a mass fraction, so density follows the reciprocal mass-weighted
/// specific volume rather than the arithmetic average of constituent densities.
/// Division floors to the game's whole-milligram material precision.
pub(crate) fn mixed_full_cube_mass(
    materials: &MaterialRegistry,
    host: MaterialId,
    gangue: MaterialId,
    gangue_ppm: u32,
) -> Mass {
    assert!((1..1_000_000).contains(&gangue_ppm));
    assert_ne!(host, gangue);
    let density = |material: MaterialId| {
        u128::from(
            materials
                .get_material(material)
                .unwrap_or_else(|| panic!("unregistered ore constituent {}", material.value()))
                .properties()
                .density_kg_per_m3(),
        )
    };
    let target_density = density(host);
    let gangue_density = density(gangue);
    let denominator = u128::from(1_000_000 - gangue_ppm) * gangue_density
        + u128::from(gangue_ppm) * target_density;
    let mass_mg = 1_000_000_u128 * 1_000_000 * target_density * gangue_density / denominator;
    Mass::from_milligrams(
        u64::try_from(mass_mg).expect("mixed mineral cell mass exceeds supported range"),
    )
}

/// Immutable behavior/material presentation shared by one or more block states.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockDefinition {
    id: BlockDefinitionId,
    name: String,
    default_state: BlockStateId,
    physical: BlockPhysicalDefinition,
    appearance: Option<BlockAppearanceId>,
}

impl BlockDefinition {
    #[must_use]
    pub fn new(
        id: BlockDefinitionId,
        name: impl Into<String>,
        default_state: BlockStateId,
        physical: BlockPhysicalDefinition,
        appearance: Option<BlockAppearanceId>,
    ) -> Self {
        let name = name.into();
        assert!(
            !name.trim().is_empty(),
            "block definition name must not be empty"
        );
        if physical.is_opaque() {
            assert!(
                appearance.is_some(),
                "opaque block definition requires appearance"
            );
        }
        Self {
            id,
            name,
            default_state,
            physical,
            appearance,
        }
    }

    #[must_use]
    pub const fn id(&self) -> BlockDefinitionId {
        self.id
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub const fn default_state(&self) -> BlockStateId {
        self.default_state
    }

    #[must_use]
    pub const fn commodity(&self) -> Option<CommodityKey> {
        self.physical.commodity()
    }

    /// Exact whole-milligram non-fluid matter represented by one occupied world cell.
    #[must_use]
    pub const fn represented_mass(&self) -> Mass {
        self.physical.represented_mass()
    }

    #[must_use]
    pub const fn material_fill_fraction_ppm(&self) -> u32 {
        self.physical.material_fill_fraction_ppm()
    }

    #[must_use]
    pub const fn appearance(&self) -> Option<BlockAppearanceId> {
        self.appearance
    }

    #[must_use]
    pub const fn collision(&self) -> BlockCollisionShape {
        self.physical.collision()
    }

    #[must_use]
    pub const fn is_opaque(&self) -> bool {
        self.physical.is_opaque()
    }

    #[must_use]
    pub const fn excavation(&self) -> Option<BlockExcavationDefinition> {
        self.physical.excavation()
    }
}

/// Immutable complete state variant. State-specific properties belong here as they are introduced;
/// runtime chunks continue to store only the compact state identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockStateDefinition {
    id: BlockStateId,
    block: BlockDefinitionId,
}

impl BlockStateDefinition {
    #[must_use]
    pub const fn new(id: BlockStateId, block: BlockDefinitionId) -> Self {
        Self { id, block }
    }

    #[must_use]
    pub const fn id(self) -> BlockStateId {
        self.id
    }

    #[must_use]
    pub const fn block(self) -> BlockDefinitionId {
        self.block
    }
}

/// Immutable authored world-cell vocabulary.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorldRegistry {
    blocks: BTreeMap<BlockDefinitionId, BlockDefinition>,
    states: BTreeMap<BlockStateId, BlockStateDefinition>,
}

impl WorldRegistry {
    pub(crate) fn new(
        blocks: impl IntoIterator<Item = BlockDefinition>,
        states: impl IntoIterator<Item = BlockStateDefinition>,
    ) -> Self {
        let mut blocks_by_id = BTreeMap::new();
        for block in blocks {
            let id = block.id();
            assert!(
                blocks_by_id.insert(id, block).is_none(),
                "duplicate block definition id {}",
                id.value()
            );
        }
        let mut states_by_id = BTreeMap::new();
        for state in states {
            let id = state.id();
            assert!(
                states_by_id.insert(id, state).is_none(),
                "duplicate block state id {}",
                id.value()
            );
        }
        let registry = Self {
            blocks: blocks_by_id,
            states: states_by_id,
        };
        registry.validate_local_references();
        registry
    }

    #[must_use]
    pub fn get_block(&self, id: BlockDefinitionId) -> Option<&BlockDefinition> {
        self.blocks.get(&id)
    }

    #[must_use]
    pub fn get_state(&self, id: BlockStateId) -> Option<BlockStateDefinition> {
        self.states.get(&id).copied()
    }

    #[must_use]
    pub fn block_for_state(&self, id: BlockStateId) -> Option<&BlockDefinition> {
        let state = self.get_state(id)?;
        self.get_block(state.block())
    }

    /// Generation and trusted-load admission share one physical substrate rule.
    /// A non-air name alone does not prove that its blocks provide ground or
    /// carry real matter for excavation and accounting.
    #[must_use]
    pub(crate) fn is_material_backed_full_cube_state(&self, state: BlockStateId) -> bool {
        self.block_for_state(state).is_some_and(|block| {
            block.collision() == BlockCollisionShape::FullCube
                && !block.represented_mass().is_zero()
        })
    }

    #[must_use]
    pub fn represented_mass_for_state(&self, id: BlockStateId) -> Option<Mass> {
        self.block_for_state(id)
            .map(BlockDefinition::represented_mass)
    }

    pub fn blocks(&self) -> impl ExactSizeIterator<Item = &BlockDefinition> {
        self.blocks.values()
    }

    pub fn states(&self) -> impl ExactSizeIterator<Item = BlockStateDefinition> + '_ {
        self.states.values().copied()
    }

    pub(crate) fn validate_references(
        &self,
        materials: &MaterialRegistry,
        textures: &TextureRegistry,
    ) {
        for block in self.blocks.values() {
            if let Some(commodity) = block.commodity() {
                assert!(
                    materials.has_commodity(commodity),
                    "block {} references missing commodity {}",
                    block.id().value(),
                    commodity.value()
                );
                if block.collision() == BlockCollisionShape::FullCube {
                    let material =
                        materials
                            .get_material(commodity.material())
                            .unwrap_or_else(|| {
                                unreachable!("registered commodity has a material definition")
                            });
                    // One cubic metre contains 1,000,000 mg per kg; scaling by the
                    // fill fraction in ppm cancels those million units exactly.
                    let expected_mass = match block
                        .excavation()
                        .and_then(BlockExcavationDefinition::gangue)
                    {
                        Some((gangue, fraction)) => {
                            assert_eq!(
                                block.material_fill_fraction_ppm(),
                                1_000_000,
                                "mixed-mineral voxel must occupy a full cubic metre",
                            );
                            mixed_full_cube_mass(materials, commodity.material(), gangue, fraction)
                        }
                        None => Mass::from_milligrams(
                            u64::from(material.properties().density_kg_per_m3())
                                .checked_mul(u64::from(block.material_fill_fraction_ppm()))
                                .unwrap_or_else(|| {
                                    panic!("full-cube material mass exceeds supported range")
                                }),
                        ),
                    };
                    assert_eq!(
                        block.represented_mass(),
                        expected_mass,
                        "full-cube block {} represented mass must follow material density",
                        block.id().value()
                    );
                }
            }
            if let Some(excavation) = block.excavation() {
                let block_commodity = block
                    .commodity()
                    .unwrap_or_else(|| unreachable!("excavation requires block commodity"));
                assert_eq!(
                    excavation.fragmented_commodity().material(),
                    block_commodity.material(),
                    "block {} excavation output must conserve its source material identity",
                    block.id().value()
                );
                assert!(
                    materials.has_commodity(excavation.fragmented_commodity()),
                    "block {} excavation references missing output commodity {}",
                    block.id().value(),
                    excavation.fragmented_commodity().value()
                );
                if let Some((gangue, _)) = excavation.gangue() {
                    assert!(
                        materials.get_material(gangue).is_some(),
                        "block {} references unregistered ore gangue",
                        block.id().value(),
                    );
                    assert_eq!(
                        block.collision(),
                        BlockCollisionShape::FullCube,
                        "grade-bearing ore must occupy a full cube",
                    );
                }
                let form = materials
                    .get_form(excavation.fragmented_commodity().form())
                    .unwrap_or_else(|| unreachable!("registered commodity has a form definition"));
                assert_eq!(
                    form.phase(),
                    MaterialPhase::Solid,
                    "block {} excavation output must be solid",
                    block.id().value()
                );
                assert_eq!(
                    form.cohesion(),
                    MaterialFormCohesion::Loose,
                    "block {} excavation output must be loose material",
                    block.id().value()
                );
            }
            if let Some(appearance) = block.appearance() {
                assert!(
                    textures.get_block(appearance).is_some(),
                    "block {} references missing appearance {}",
                    block.id().value(),
                    appearance.value()
                );
            }
        }
    }

    fn validate_local_references(&self) {
        let air = self
            .states
            .get(&BlockStateId::AIR)
            .unwrap_or_else(|| panic!("world registry must define the canonical air state"));
        assert_eq!(
            air.block(),
            BlockDefinitionId::AIR,
            "canonical air state must reference canonical air block"
        );
        let air_block = self
            .blocks
            .get(&BlockDefinitionId::AIR)
            .unwrap_or_else(|| panic!("world registry must define the canonical air block"));
        assert_eq!(
            air_block.default_state(),
            BlockStateId::AIR,
            "canonical air block must default to canonical air state"
        );
        assert_eq!(air_block.collision(), BlockCollisionShape::Empty);
        assert!(!air_block.is_opaque());
        assert!(air_block.commodity().is_none());
        assert_eq!(air_block.represented_mass(), Mass::ZERO);
        assert!(air_block.appearance().is_none());
        assert!(air_block.excavation().is_none());

        let maximum_cell_mass = u64::MAX
            / u64::try_from(SECTION_CELL_COUNT)
                .unwrap_or_else(|_| unreachable!("section cell count fits u64"));
        for block in self.blocks.values() {
            assert!(
                block.represented_mass().milligrams() <= maximum_cell_mass,
                "block {} represented mass exceeds compact-section aggregate mass capacity",
                block.id().value()
            );
            let state = self.states.get(&block.default_state()).unwrap_or_else(|| {
                panic!(
                    "block {} references missing default state {}",
                    block.id().value(),
                    block.default_state().value()
                )
            });
            assert_eq!(
                state.block(),
                block.id(),
                "block {} default state belongs to another block",
                block.id().value()
            );
        }
        for state in self.states.values() {
            assert!(
                self.blocks.contains_key(&state.block()),
                "block state {} references missing block {}",
                state.id().value(),
                state.block().value()
            );
        }
    }
}
