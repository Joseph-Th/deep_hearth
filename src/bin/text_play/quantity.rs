//! Exact player-entered physical quantities, independent of the action that owns them.

use deep_hearth::core::quantity::{Mass, Volume};

/// Parse all player-selected solid-matter quantities at inventory's exact
/// milligram precision. Gathering, extraction and hand processing must use
/// the same representation instead of stranding fractional physical remains.
pub(super) fn parse_decimal_grams(text: &str, quantity: &str) -> Result<Mass, String> {
    parse_decimal_milli(text, quantity, "grams").map(Mass::from_milligrams)
}

/// Parse milliliters at fluid custody's exact microliter precision.
pub(super) fn parse_decimal_ml(text: &str, quantity: &str) -> Result<Volume, String> {
    parse_decimal_milli(text, quantity, "milliliters").map(Volume::from_microliters)
}

fn parse_decimal_milli(text: &str, quantity: &str, units: &str) -> Result<u64, String> {
    u64::try_from(parse_decimal_units(text, quantity, units, 3)?)
        .map_err(|_| format!("{quantity} is too large"))
}

/// Convert a decimal display unit to its exact integer custody unit, without
/// rounding or using floating point.
pub(super) fn parse_decimal_units(
    text: &str,
    quantity: &str,
    units: &str,
    precision: u32,
) -> Result<u128, String> {
    let invalid =
        || format!("{quantity} must be decimal {units} (up to {precision} fractional digits)");
    let (whole, fractional) = match text.split_once('.') {
        Some((whole, fractional)) if (1..=precision as usize).contains(&fractional.len()) => {
            (whole, Some(fractional))
        }
        Some(_) => return Err(invalid()),
        None => (text, None),
    };
    if whole.is_empty()
        || !whole.bytes().all(|byte| byte.is_ascii_digit())
        || fractional.is_some_and(|fraction| !fraction.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return Err(invalid());
    }
    let too_large = || format!("{quantity} is too large");
    let whole = whole.parse::<u128>().map_err(|_| too_large())?;
    let scale = 10_u128.checked_pow(precision).ok_or_else(too_large)?;
    let fractional_units = match fractional {
        Some(fraction) => {
            let digits = fraction.parse::<u128>().map_err(|_| invalid())?;
            digits * (scale / 10_u128.pow(fraction.len() as u32))
        }
        None => 0,
    };
    whole
        .checked_mul(scale)
        .and_then(|amount| amount.checked_add(fractional_units))
        .ok_or_else(too_large)
}
