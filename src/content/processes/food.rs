//! Primitive preservation process names exposed through the ordinary recipe book.

use crate::production::ProcessDefinition;

use super::{
    PROCESS_CURE_SMALL_TUBER_PORTION, PROCESS_CURE_WILD_TUBERS, PROCESS_SORT_BERRIES,
    PROCESS_SORT_GRAIN_FOR_WINTER, PROCESS_SORT_LEGUMES_FOR_WINTER,
    PROCESS_SORT_SMALL_BERRY_PORTION, PROCESS_SORT_SMALL_GRAIN_PORTION,
    PROCESS_SORT_SMALL_LEGUME_PORTION, PROCESS_SORT_SMALL_NUT_PORTION,
    PROCESS_SORT_WILD_NUTS_FOR_WINTER, PROCESS_TRIM_FUNGI, PROCESS_TRIM_SMALL_FUNGI_PORTION,
};

pub(super) fn definitions() -> [ProcessDefinition; 12] {
    [
        ProcessDefinition::new(
            PROCESS_SORT_WILD_NUTS_FOR_WINTER,
            "sort wild nuts for winter",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_CURE_WILD_TUBERS,
            "trim and cure wild tubers",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SORT_SMALL_NUT_PORTION,
            "sort wild nuts for winter (small portion)",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_CURE_SMALL_TUBER_PORTION,
            "trim and cure wild tubers (small portion)",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SORT_GRAIN_FOR_WINTER,
            "clean and sort grain for winter",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SORT_SMALL_GRAIN_PORTION,
            "clean and sort grain for winter (small portion)",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SORT_LEGUMES_FOR_WINTER,
            "sort dry legumes for winter",
            Vec::new(),
        ),
        ProcessDefinition::new(
            PROCESS_SORT_SMALL_LEGUME_PORTION,
            "sort dry legumes for winter (small portion)",
            Vec::new(),
        ),
        ProcessDefinition::new(PROCESS_SORT_BERRIES, "sort sound berries", Vec::new()),
        ProcessDefinition::new(
            PROCESS_SORT_SMALL_BERRY_PORTION,
            "sort sound berries (small portion)",
            Vec::new(),
        ),
        ProcessDefinition::new(PROCESS_TRIM_FUNGI, "trim woodland fungi", Vec::new()),
        ProcessDefinition::new(
            PROCESS_TRIM_SMALL_FUNGI_PORTION,
            "trim woodland fungi (small portion)",
            Vec::new(),
        ),
    ]
}
