//! Persistent player survival values and nutrition state.

use serde::{Deserialize, Serialize};

use crate::core::quantity::{Energy, Volume};

use crate::survival::FoodCategory;

use super::NUTRITION_PARTS_PER_MILLION;

/// Player vitality in normalized parts per million.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Vitality(u32);

impl Vitality {
    pub const MAXIMUM: Self = Self(crate::core::arithmetic::NORMALIZED_PARTS_PER_MILLION);
    pub const ZERO: Self = Self(0);

    #[must_use]
    pub const fn parts_per_million(self) -> u32 {
        self.0
    }

    pub(crate) const fn from_parts_per_million_unchecked(value: u32) -> Self {
        Self(value)
    }
}

/// Persistent recent dietary contribution by broad food category.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NutritionReserves {
    grain: u32,
    fruit: u32,
    protein: u32,
}

impl NutritionReserves {
    pub const FULL: Self = Self {
        grain: NUTRITION_PARTS_PER_MILLION,
        fruit: NUTRITION_PARTS_PER_MILLION,
        protein: NUTRITION_PARTS_PER_MILLION,
    };

    #[must_use]
    pub const fn get(self, category: FoodCategory) -> u32 {
        match category {
            FoodCategory::Grain => self.grain,
            FoodCategory::Fruit => self.fruit,
            FoodCategory::Protein => self.protein,
        }
    }

    #[must_use]
    pub const fn quality_ppm(self) -> u32 {
        // Each food group contributes to recovery, while the least supplied group still limits
        // half the potential. A forager without grain can heal slowly rather than having all
        // recovery silently disabled despite adequate food, water, and warmth.
        let weakest = if self.grain <= self.fruit && self.grain <= self.protein {
            self.grain
        } else if self.fruit <= self.protein {
            self.fruit
        } else {
            self.protein
        };
        (self.grain + self.fruit + self.protein + weakest * 3) / 6
    }

    pub(crate) fn add(self, category: FoodCategory, gain: u32) -> (Self, u32) {
        let before = self.get(category);
        let after = before.saturating_add(gain).min(NUTRITION_PARTS_PER_MILLION);
        let mut next = self;
        match category {
            FoodCategory::Grain => next.grain = after,
            FoodCategory::Fruit => next.fruit = after,
            FoodCategory::Protein => next.protein = after,
        }
        (next, after - before)
    }

    pub(crate) fn decay(self, amount: u32) -> Self {
        Self {
            grain: self.grain.saturating_sub(amount),
            fruit: self.fruit.saturating_sub(amount),
            protein: self.protein.saturating_sub(amount),
        }
    }

    #[cfg(test)]
    pub(in crate::survival) const fn from_parts_per_million(
        grain: u32,
        fruit: u32,
        protein: u32,
    ) -> Self {
        Self {
            grain,
            fruit,
            protein,
        }
    }
}

/// Debt is measured in ordinary 3.6-second simulation ticks.
pub const WAKE_DEBT_WARNING_TICKS: u64 = crate::content::DEFAULT_TICKS_PER_DAY * 2 / 3;
pub const MAX_WAKE_DEBT_TICKS: u64 = crate::content::DEFAULT_TICKS_PER_DAY * 2;

/// Persistent survival quantities for the single locally controlled player.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayerSurvivalRecord {
    metabolic_energy: Energy,
    hydration: Volume,
    vitality: Vitality,
    nutrition: NutritionReserves,
    vitality_recovery_remainder: u32,
    thermal_comfort_ppm: u32,
    wake_debt_ticks: u64,
    wetness_ppm: u32,
}

impl PlayerSurvivalRecord {
    #[must_use]
    pub const fn wake_debt_ticks(self) -> u64 {
        self.wake_debt_ticks
    }

    #[must_use]
    pub const fn wetness_ppm(self) -> u32 {
        self.wetness_ppm
    }

    #[must_use]
    pub(crate) const fn with_wetness(mut self, wetness_ppm: u32) -> Self {
        self.wetness_ppm = wetness_ppm;
        self
    }

    #[must_use]
    pub const fn is_fatigued(self) -> bool {
        self.wake_debt_ticks >= WAKE_DEBT_WARNING_TICKS
    }

    #[must_use]
    pub(crate) const fn with_wake_debt(mut self, ticks: u64) -> Self {
        self.wake_debt_ticks = ticks;
        self
    }

    #[must_use]
    pub const fn metabolic_energy(self) -> Energy {
        self.metabolic_energy
    }

    #[must_use]
    pub const fn hydration(self) -> Volume {
        self.hydration
    }

    #[must_use]
    pub const fn vitality(self) -> Vitality {
        self.vitality
    }

    #[must_use]
    pub const fn nutrition(self) -> NutritionReserves {
        self.nutrition
    }

    #[must_use]
    pub(crate) const fn vitality_recovery_remainder(self) -> u32 {
        self.vitality_recovery_remainder
    }

    #[must_use]
    pub const fn thermal_comfort_ppm(self) -> u32 {
        self.thermal_comfort_ppm
    }
}

pub(crate) const fn player_record(
    metabolic_energy: Energy,
    hydration: Volume,
    vitality: Vitality,
    nutrition: NutritionReserves,
    vitality_recovery_remainder: u32,
) -> PlayerSurvivalRecord {
    player_record_with_thermal_comfort(
        metabolic_energy,
        hydration,
        vitality,
        nutrition,
        vitality_recovery_remainder,
        crate::core::arithmetic::NORMALIZED_PARTS_PER_MILLION,
    )
}

pub(crate) const fn player_record_with_thermal_comfort(
    metabolic_energy: Energy,
    hydration: Volume,
    vitality: Vitality,
    nutrition: NutritionReserves,
    vitality_recovery_remainder: u32,
    thermal_comfort_ppm: u32,
) -> PlayerSurvivalRecord {
    PlayerSurvivalRecord {
        metabolic_energy,
        hydration,
        vitality,
        nutrition,
        vitality_recovery_remainder,
        thermal_comfort_ppm,
        wake_debt_ticks: 0,
        wetness_ppm: 0,
    }
}
