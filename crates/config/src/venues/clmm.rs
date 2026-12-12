use crate::validation::{
    ValidationError, is_address, validate_nonzero_options, validate_order_caps,
    validate_positive_option, validate_venue_instrument,
};
use monte_core::InstrumentId;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Univ3VenueConfig {
    #[serde(default)]
    pub instrument: Option<InstrumentId>,
    #[serde(default)]
    pub tick_size: Option<f64>,
    #[serde(default)]
    pub pool_address: Option<String>,
    /// Deployed owner-only `MonteClmmExecutor` contract holding trading funds.
    #[serde(default)]
    pub executor_address: Option<String>,
    /// Width of each GTC limit range order in multiples of the pool's
    /// `tick_spacing` (defaults to `1`).
    #[serde(default)]
    pub range_tick_spacings: Option<u32>,
    #[serde(default)]
    pub pending_timeout_secs: Option<u64>,
    #[serde(default)]
    pub shutdown_grace_secs: Option<u64>,
    #[serde(default)]
    pub max_order_quantity: Option<f64>,
    #[serde(default)]
    pub max_order_quote_notional: Option<f64>,
    #[serde(default)]
    pub target_base_quantity: Option<f64>,
    #[serde(default)]
    pub private_key_env: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Univ4VenueConfig {
    #[serde(default)]
    pub instrument: Option<InstrumentId>,
    #[serde(default)]
    pub tick_size: Option<f64>,
    /// Defaults to Monad's Uniswap v4 `PoolManager`.
    #[serde(default)]
    pub pool_manager_address: Option<String>,
    #[serde(default)]
    pub currency0: Option<String>,
    #[serde(default)]
    pub currency1: Option<String>,
    #[serde(default)]
    pub fee: Option<u32>,
    #[serde(default)]
    pub tick_spacing: Option<i32>,
    /// Defaults to the zero address (pools with hooks are refused).
    #[serde(default)]
    pub hooks: Option<String>,
    /// Deployed owner-only `MonteClmmExecutor` contract holding trading funds.
    #[serde(default)]
    pub executor_address: Option<String>,
    /// Width of each GTC limit range order in multiples of the pool's
    /// `tick_spacing` (defaults to `1`).
    #[serde(default)]
    pub range_tick_spacings: Option<u32>,
    #[serde(default)]
    pub pending_timeout_secs: Option<u64>,
    #[serde(default)]
    pub shutdown_grace_secs: Option<u64>,
    #[serde(default)]
    pub max_order_quantity: Option<f64>,
    #[serde(default)]
    pub max_order_quote_notional: Option<f64>,
    #[serde(default)]
    pub target_base_quantity: Option<f64>,
    #[serde(default)]
    pub private_key_env: Option<String>,
}

const ZERO_ADDRESS: &str = "0x0000000000000000000000000000000000000000";

fn validate_required_address(
    value: Option<&str>,
    path: &str,
    errors: &mut Vec<ValidationError>,
) -> Option<String> {
    match value {
        None => {
            errors.push(ValidationError::new(path, "missing 20-byte hex address"));
            None
        }
        Some(raw) if !is_address(raw) => {
            errors.push(ValidationError::new(
                path,
                "must be a 20-byte 0x-prefixed hex address",
            ));
            None
        }
        Some(raw) => Some(raw.to_ascii_lowercase()),
    }
}

pub(crate) fn validate_univ3_venue(venue: &Univ3VenueConfig, errors: &mut Vec<ValidationError>) {
    validate_venue_instrument(venue.instrument.as_ref(), "UNIV3.", "Univ3", errors);
    validate_positive_option(venue.tick_size, "venue.tick_size", errors);
    validate_required_address(venue.pool_address.as_deref(), "venue.pool_address", errors);
    validate_required_address(
        venue.executor_address.as_deref(),
        "venue.executor_address",
        errors,
    );
    if venue.range_tick_spacings == Some(0) {
        errors.push(ValidationError::new(
            "venue.range_tick_spacings",
            "must be positive",
        ));
    }
    validate_nonzero_options(
        &[
            (venue.pending_timeout_secs, "venue.pending_timeout_secs"),
            (venue.shutdown_grace_secs, "venue.shutdown_grace_secs"),
        ],
        errors,
    );
    validate_order_caps(
        venue.max_order_quantity,
        venue.max_order_quote_notional,
        errors,
    );
}

pub(crate) fn validate_univ4_venue(venue: &Univ4VenueConfig, errors: &mut Vec<ValidationError>) {
    validate_venue_instrument(venue.instrument.as_ref(), "UNIV4.", "Univ4", errors);
    validate_positive_option(venue.tick_size, "venue.tick_size", errors);
    if let Some(manager) = venue.pool_manager_address.as_deref() {
        validate_required_address(Some(manager), "venue.pool_manager_address", errors);
    }
    let c0 = validate_required_address(venue.currency0.as_deref(), "venue.currency0", errors);
    let c1 = validate_required_address(venue.currency1.as_deref(), "venue.currency1", errors);
    if let (Some(c0), Some(c1)) = (c0, c1)
        && c0 >= c1
    {
        errors.push(ValidationError::new(
            "venue.currency0",
            "must be strictly less than venue.currency1",
        ));
    }
    if let Some(hooks) = venue.hooks.as_deref() {
        if !is_address(hooks) {
            errors.push(ValidationError::new(
                "venue.hooks",
                "must be a 20-byte 0x-prefixed hex address",
            ));
        } else if !hooks.eq_ignore_ascii_case(ZERO_ADDRESS) {
            errors.push(ValidationError::new(
                "venue.hooks",
                "pools with hooks are not supported",
            ));
        }
    }
    match venue.fee {
        None => errors.push(ValidationError::new(
            "venue.fee",
            "missing pool fee in pips",
        )),
        Some(fee) if fee >= 1_000_000 => {
            errors.push(ValidationError::new(
                "venue.fee",
                "must be < 1_000_000 pips",
            ));
        }
        Some(_) => {}
    }
    match venue.tick_spacing {
        None => errors.push(ValidationError::new(
            "venue.tick_spacing",
            "missing pool tick spacing",
        )),
        Some(ts) if ts <= 0 => {
            errors.push(ValidationError::new(
                "venue.tick_spacing",
                "must be positive",
            ));
        }
        Some(_) => {}
    }
    validate_required_address(
        venue.executor_address.as_deref(),
        "venue.executor_address",
        errors,
    );
    if venue.range_tick_spacings == Some(0) {
        errors.push(ValidationError::new(
            "venue.range_tick_spacings",
            "must be positive",
        ));
    }
    validate_nonzero_options(
        &[
            (venue.pending_timeout_secs, "venue.pending_timeout_secs"),
            (venue.shutdown_grace_secs, "venue.shutdown_grace_secs"),
        ],
        errors,
    );
    validate_order_caps(
        venue.max_order_quantity,
        venue.max_order_quote_notional,
        errors,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use monte_core::InstrumentId;

    fn valid_v4() -> Univ4VenueConfig {
        Univ4VenueConfig {
            instrument: Some(InstrumentId::from("UNIV4.143.MONUSDC_500")),
            tick_size: Some(0.00001),
            pool_manager_address: None,
            currency0: Some("0x0000000000000000000000000000000000000000".to_owned()),
            currency1: Some("0x754704bc059f8c67012fed69bc8a327a5aafb603".to_owned()),
            fee: Some(500),
            tick_spacing: Some(10),
            hooks: None,
            executor_address: Some("0x1111111111111111111111111111111111111111".to_owned()),
            range_tick_spacings: Some(2),
            pending_timeout_secs: None,
            shutdown_grace_secs: None,
            max_order_quantity: None,
            max_order_quote_notional: None,
            target_base_quantity: Some(100.0),
            private_key_env: None,
        }
    }

    #[test]
    fn validates_univ4_addresses_hooks_and_ordering() {
        let mut errors = Vec::new();
        validate_univ4_venue(&valid_v4(), &mut errors);
        assert!(errors.is_empty(), "{errors:?}");

        let mut bad = valid_v4();
        bad.hooks = Some("0x2222222222222222222222222222222222222222".to_owned());
        bad.currency0 = Some("0x9999999999999999999999999999999999999999".to_owned());
        bad.executor_address = Some("not-an-address".to_owned());
        bad.range_tick_spacings = Some(0);
        validate_univ4_venue(&bad, &mut errors);
        let paths: Vec<_> = errors.iter().map(|e| e.path.as_str()).collect();
        assert!(paths.contains(&"venue.hooks"), "{paths:?}");
        assert!(paths.contains(&"venue.currency0"), "{paths:?}");
        assert!(paths.contains(&"venue.executor_address"), "{paths:?}");
        assert!(paths.contains(&"venue.range_tick_spacings"), "{paths:?}");
    }
}
