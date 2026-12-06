//! Primitive preservation process names exposed through the ordinary recipe book.

use crate::production::ProcessDefinition;

use super::{
    PROCESS_CURE_SMALL_TUBER_PORTION, PROCESS_CURE_WILD_TUBERS, PROCESS_SORT_SMALL_NUT_PORTION,
    PROCESS_SORT_WILD_NUTS_FOR_WINTER,
};

pub(super) fn definitions() -> [ProcessDefinition; 4] {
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
    ]
}
