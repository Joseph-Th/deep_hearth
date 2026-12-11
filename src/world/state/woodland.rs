//! Indexed living woodland, finite biomass growth, and permanent tree history.

use super::{
    FelledTreeRecord, SoilCutRecord, TransplantedTreeRecord, TreeRecord, TreeSpatialKey,
    VoxelCoord, WorldRegistry, WorldState,
};

impl WorldState {
    /// Standing trees are indexed by root location, not repeatedly scanned as block entities.
    pub fn trees(&self) -> impl Iterator<Item = &TreeRecord> {
        self.trees.values()
    }

    #[must_use]
    pub fn tree_at(&self, root: VoxelCoord) -> Option<&TreeRecord> {
        self.trees.get(&TreeSpatialKey::from(root))
    }

    /// Query only the X/Z columns in this fixed-radius horizontal footprint.
    /// Each X range is independently bounded by Z in the sole spatial index,
    /// even if the player has explored arbitrarily far along either axis.
    pub(crate) fn trees_near_horizontal(
        &self,
        position: VoxelCoord,
        radius: i64,
    ) -> impl Iterator<Item = &TreeRecord> {
        let low = position.x().saturating_sub(radius);
        let high = position.x().saturating_add(radius);
        let low_z = position.z().saturating_sub(radius);
        let high_z = position.z().saturating_add(radius);
        (low..=high).flat_map(move |x| {
            self.trees
                .range(
                    TreeSpatialKey::new(x, low_z, i64::MIN)
                        ..=TreeSpatialKey::new(x, high_z, i64::MAX),
                )
                .map(|(_, tree)| tree)
        })
    }

    /// World-history receipts are for diagnostics and trusted-load checks, not discovery.
    pub(crate) fn felled_trees(&self) -> impl Iterator<Item = &FelledTreeRecord> {
        self.felled_trees.values()
    }

    pub(crate) fn transplants(&self) -> impl Iterator<Item = &TransplantedTreeRecord> {
        self.transplants.iter()
    }

    #[must_use]
    pub(crate) const fn committed_assimilated_wood_milligrams(&self) -> u128 {
        self.assimilated_wood_milligrams
    }

    /// Physical trunk voxels have the same collision authority as terrain blocks.
    #[must_use]
    pub fn tree_trunk_at(&self, voxel: VoxelCoord) -> Option<&TreeRecord> {
        self.tree_at(voxel).or_else(|| {
            let below_y = voxel.y().checked_sub(1)?;
            self.tree_at(VoxelCoord::new(voxel.x(), below_y, voxel.z()))
        })
    }

    /// Bounded trunk lookup in canonical X/Z/Y root order. Roots one cell
    /// below the bounds can still obstruct them with their upper trunk.
    pub(crate) fn first_tree_trunk_in_bounds(
        &self,
        bounds: crate::spatial::VoxelBounds,
    ) -> Option<VoxelCoord> {
        let min = bounds.min();
        let max = bounds.max_exclusive();
        let from = TreeSpatialKey::new(min.x(), min.z(), min.y().saturating_sub(1));
        let to = TreeSpatialKey::new(max.x() - 1, max.z() - 1, max.y() - 1);
        for (_, tree) in crate::spatial::indexed_positions_in_box(&self.trees, from, to) {
            let root = tree.root();
            if bounds.has_voxel(root) {
                return Some(root);
            }
            if let Some(y) = root.y().checked_add(1) {
                let upper = VoxelCoord::new(root.x(), y, root.z());
                if bounds.has_voxel(upper) {
                    return Some(upper);
                }
            }
        }
        None
    }

    /// Current cumulative external biosynthesis, including the mass still held by living trees.
    /// A projection avoids incrementing every tree on every 3.6-second simulation tick.
    pub(crate) fn assimilated_wood_at(
        &self,
        at: crate::core::time::SimulationTick,
    ) -> Option<crate::core::quantity::AggregateMass> {
        let mut total = self.assimilated_wood_milligrams.checked_add(
            (self.woodland_births.len() as u128).checked_mul(u128::from(
                crate::world::woodland_population::RECRUIT_WOOD.milligrams(),
            ))?,
        )?;
        for tree in self.trees.values() {
            let gained = tree.accumulated_growth_input(at)?;
            total = total.checked_add(u128::from(gained))?;
        }
        Some(crate::core::quantity::AggregateMass::from_milligrams(total))
    }

    pub(crate) fn woodland_water(
        &self,
    ) -> impl Iterator<Item = &crate::world::woodland_water::WoodlandWaterReceipt> {
        self.woodland_water.iter()
    }

    pub(in crate::world) fn woodland_water_settled_at_or_after(
        &self,
        at: crate::core::time::SimulationTick,
    ) -> bool {
        self.woodland_water
            .last()
            .is_some_and(|receipt| receipt.at >= at)
    }

    /// The daily planner has checked both owner revisions and the finite
    /// withdrawal before this batch is applied.
    pub(in crate::world) fn apply_woodland_water(
        &mut self,
        receipts: Vec<crate::world::woodland_water::WoodlandWaterReceipt>,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(!receipts.is_empty());
        for receipt in receipts {
            let tree = self
                .trees
                .get_mut(&TreeSpatialKey::from(receipt.root))
                .expect("planned living tree");
            assert_eq!(tree.identity(), receipt.identity());
            *tree = tree
                .with_water_uptake(receipt.at, receipt.water)
                .expect("planned water growth");
            self.woodland_water.push(receipt);
        }
        self.revision = next_revision;
    }

    pub(crate) fn woodland_nutrients(
        &self,
    ) -> &[crate::world::woodland_nutrients::WoodlandNutrientReceipt] {
        &self.woodland_nutrients
    }

    pub(in crate::world) fn apply_woodland_nutrients(
        &mut self,
        receipts: Vec<crate::world::woodland_nutrients::WoodlandNutrientReceipt>,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(!receipts.is_empty());
        for receipt in receipts {
            let tree = self
                .trees
                .get_mut(&TreeSpatialKey::from(receipt.root))
                .expect("planned living tree");
            assert_eq!(tree.identity(), receipt.identity());
            *tree = tree
                .with_nutrient_uptake(receipt.at, receipt.minerals)
                .expect("planned nutrient growth");
            self.woodland_nutrients.push(receipt);
        }
        self.revision = next_revision;
    }

    pub(crate) fn woodland_hydric(&self) -> &[crate::world::woodland_drought::HydricReceipt] {
        &self.woodland_hydric
    }

    pub(in crate::world) fn apply_woodland_hydric(
        &mut self,
        receipts: Vec<crate::world::woodland_drought::HydricReceipt>,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(!receipts.is_empty());
        for receipt in receipts {
            let tree = self
                .trees
                .get_mut(&TreeSpatialKey::from(receipt.root))
                .expect("sampled living tree");
            *tree = receipt.replay(*tree).expect("planned hydric transition");
            self.woodland_hydric.push(receipt);
        }
        self.revision = next_revision;
    }

    pub(crate) fn woodland_light(&self) -> &[crate::world::woodland_light::TreeLightReceipt] {
        &self.woodland_light
    }

    pub(in crate::world) fn apply_woodland_light(
        &mut self,
        receipts: Vec<crate::world::woodland_light::TreeLightReceipt>,
        next_revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(next_revision));
        assert!(!receipts.is_empty());
        for receipt in receipts {
            let tree = self
                .trees
                .get_mut(&TreeSpatialKey::from(receipt.root))
                .expect("sampled living tree");
            assert_eq!(tree.identity(), receipt.identity);
            *tree = tree
                .with_light(receipt.at, receipt.light_ppm)
                .expect("planned light transition");
            self.woodland_light.push(receipt);
        }
        self.revision = next_revision;
    }

    pub(crate) fn woodland_births(
        &self,
    ) -> impl Iterator<Item = &crate::world::woodland_population::TreeBirthRecord> {
        self.woodland_births.values()
    }

    pub(in crate::world) fn birth_at(
        &self,
        identity: crate::world::trees::TreeIdentity,
    ) -> Option<&crate::world::woodland_population::TreeBirthRecord> {
        self.woodland_births.get(&identity)
    }

    /// Historical establishment is evidence of a viable microsite, not
    /// permission to bypass current soil, occupancy or competition checks.
    pub(in crate::world) fn previously_wooded_origin(&self, origin: VoxelCoord) -> bool {
        use crate::core::time::SimulationTick;
        use crate::world::trees::TreeIdentity;
        let first = TreeIdentity::new(origin, SimulationTick::ZERO);
        let last = TreeIdentity::new(origin, SimulationTick::new(u64::MAX));
        self.felled_trees.contains_key(&first)
            || self.woodland_births.range(first..=last).next().is_some()
    }

    pub(in crate::world) fn apply_woodland_births(
        &mut self,
        births: Vec<crate::world::woodland_population::TreeBirthRecord>,
        revision: u64,
    ) {
        assert_eq!(self.revision.checked_add(1), Some(revision));
        assert!(!births.is_empty());
        let seed = self
            .generation_profile()
            .expect("generated woodland")
            .seed();
        for birth in births {
            let tree = TreeRecord::recruited(birth.origin, birth.species, seed, birth.at);
            assert!(
                self.trees
                    .insert(TreeSpatialKey::from(birth.origin), tree)
                    .is_none()
            );
            assert!(
                self.woodland_births
                    .insert(birth.identity(), birth)
                    .is_none()
            );
        }
        self.revision = revision;
    }

    pub(crate) fn soil_cuts(&self) -> impl Iterator<Item = &SoilCutRecord> {
        self.soil_cuts.iter()
    }

    /// Update only a tree directly rooted in the changed cell. The elapsed
    /// interval is settled using the old rate before excavation or backfill.
    pub(super) fn record_soil_cut(
        &mut self,
        cut: SoilCutRecord,
        full: crate::core::quantity::Mass,
    ) {
        assert!(!cut.before.is_zero() && cut.remaining != cut.before && cut.remaining <= full);
        assert!(self.soil_cuts.last().is_none_or(|prior| prior.at <= cut.at));
        if let Some(y) = cut.cell.y().checked_add(1) {
            let root = VoxelCoord::new(cut.cell.x(), y, cut.cell.z());
            if let Some(tree) = self.trees.get_mut(&TreeSpatialKey::from(root)) {
                let fraction = crate::world::trees::root_soil_fraction(cut.remaining, full);
                *tree = tree.with_root_soil(fraction, cut.at);
            }
        }
        self.soil_cuts.push(cut);
    }

    /// Move a juvenile's complete woody biomass without creating or consuming matter.
    /// The seed origin stays attached so future felling and trusted replay can audit it.
    pub(crate) fn transplant_tree(
        &mut self,
        registry: &WorldRegistry,
        from: VoxelCoord,
        to: VoxelCoord,
        expected_revision: u64,
        next_revision: u64,
        at: crate::core::time::SimulationTick,
    ) {
        assert_eq!(self.revision, expected_revision);
        assert_eq!(expected_revision.checked_add(1), Some(next_revision));
        assert!(
            !self.trees.contains_key(&TreeSpatialKey::from(to)),
            "validated transplant destination occupied"
        );
        let tree = self
            .trees
            .remove(&TreeSpatialKey::from(from))
            .expect("validated sapling disappeared");
        let seed = self
            .generation_profile()
            .expect("transplant requires generated terrain")
            .seed();
        let site = crate::world::trees::SiteGrowth::at_root(seed, to);
        let floor = VoxelCoord::new(
            to.x(),
            to.y().checked_sub(1).expect("validated root floor"),
            to.z(),
        );
        let full = registry
            .represented_mass_for_state(crate::content::BLOCK_STATE_SOIL)
            .expect("validated soil definition");
        let remaining = self
            .represented_mass_at(registry, floor)
            .expect("validated soil mass");
        let fraction = crate::world::trees::root_soil_fraction(remaining, full);
        assert!(
            self.trees
                .insert(
                    TreeSpatialKey::from(to),
                    tree.transplanted_to(to, site, fraction, at)
                )
                .is_none()
        );
        self.transplants
            .push(TransplantedTreeRecord::new(tree.identity(), from, to, at));
        self.revision = next_revision;
    }

    pub(crate) fn remove_felled_tree(
        &mut self,
        root: VoxelCoord,
        expected_revision: u64,
        next_revision: u64,
        at: crate::core::time::SimulationTick,
    ) {
        self.remove_tree_into_surface(root, expected_revision, next_revision, at, None);
    }

    pub(in crate::world) fn remove_tree_into_surface(
        &mut self,
        root: VoxelCoord,
        expected_revision: u64,
        next_revision: u64,
        at: crate::core::time::SimulationTick,
        death: Option<crate::world::woodland_population::NaturalDeath>,
    ) {
        assert_eq!(self.revision, expected_revision);
        assert_eq!(expected_revision.checked_add(1), Some(next_revision));
        let tree = self
            .trees
            .remove(&TreeSpatialKey::from(root))
            .expect("validated standing tree disappeared");
        let gained = tree
            .accumulated_growth_input(at)
            .expect("tree biomass must retain incorporated mineral matter");
        self.assimilated_wood_milligrams = self
            .assimilated_wood_milligrams
            .checked_add(u128::from(gained))
            .expect("validated tree felling must retain external biosynthesis headroom");
        let record = FelledTreeRecord::new(tree, at);
        let record = death.map_or(record, |death| record.with_natural_death(death));
        assert!(
            self.felled_trees.insert(tree.identity(), record).is_none(),
            "one biological identity may only be removed once"
        );
        self.revision = next_revision;
    }
}

#[cfg(test)]
#[path = "woodland_tests.rs"]
mod tests;
