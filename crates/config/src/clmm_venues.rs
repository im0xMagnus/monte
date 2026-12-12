use monte_core::InstrumentId;
use serde::Deserialize;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Univ3VenueConfig {
    #[serde(default)]
    pub instrument: Option<InstrumentId>,
    /// EVM chain ID; defaults to the instrument's chain segment (or Monad 143).
    #[serde(default)]
    pub chain_id: Option<u64>,
    #[serde(default)]
    pub tick_size: Option<f64>,
    /// Optional Uniswap v3 / CLMM factory override; defaults to the chain's factory.
    #[serde(default)]
    pub factory_address: Option<String>,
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

impl Univ3VenueConfig {
    /// Resolve the venue's EVM chain ID, inferring from `instrument` if `chain_id` is unset.
    pub fn resolved_chain_id(&self) -> u64 {
        resolve_clmm_chain_id(self.chain_id, self.instrument.as_ref())
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Univ4VenueConfig {
    #[serde(default)]
    pub instrument: Option<InstrumentId>,
    /// EVM chain ID; defaults to the instrument's chain segment (or Monad 143).
    #[serde(default)]
    pub chain_id: Option<u64>,
    #[serde(default)]
    pub tick_size: Option<f64>,
    /// Optional override; defaults to the configured chain's Uniswap v4 `PoolManager`.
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

impl Univ4VenueConfig {
    /// Resolve the venue's EVM chain ID, inferring from `instrument` if `chain_id` is unset.
    pub fn resolved_chain_id(&self) -> u64 {
        resolve_clmm_chain_id(self.chain_id, self.instrument.as_ref())
    }
}

pub(crate) fn parse_clmm_instrument_chain_id(instrument: &str) -> Option<u64> {
    let mut parts = instrument.split('.');
    let _venue = parts.next()?;
    let chain = parts.next()?;
    let symbol = parts.next()?;
    if symbol.is_empty() || parts.next().is_some() {
        return None;
    }
    chain.parse::<u64>().ok()
}

fn resolve_clmm_chain_id(explicit: Option<u64>, instrument: Option<&InstrumentId>) -> u64 {
    explicit
        .or_else(|| instrument.and_then(|id| parse_clmm_instrument_chain_id(id.as_str())))
        .unwrap_or(143)
}
