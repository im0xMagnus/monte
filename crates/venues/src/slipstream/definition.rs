//! Slipstream market definitions: `SLIPSTREAM.<chain ID>.<BASE><QUOTE>_<tick_spacing>`.
//!
//! Because Slipstream pools on Elysium use a dynamic `swapFeeManager`, the
//! immutable pool key `(token0, token1, tickSpacing)` rather than instantaneous
//! `fee()` forms the instrument suffix. Both `fee()` and `unstakedFee()` are
//! still captured in the definition and on every snapshot.

use crate::clmm::orient_pair;
use crate::evm::abi::{address_word, int_word};
use crate::evm::hex::{address_hex, parse_contract_address};
use crate::evm::market_definition::{MarketKind, Token, ViewCall, fetch_token, view, word_address, word_u128};
use crate::univ3::definition::fetch_v3_pool_views;
use serde::{Deserialize, Serialize};

/// The instrument ID prefix.
pub const VENUE: &str = "SLIPSTREAM";
/// Bumped when [`MarketDefinition`] changes shape.
pub const DEFINITION_SCHEMA_VERSION: u32 = 1;

/// Resolved metadata for one Slipstream pool, written into Avro segment headers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketDefinition {
    pub schema_version: u32,
    pub instrument: String,
    pub chain_id: u64,
    pub factory: String,
    pub pool_address: String,
    pub kind: MarketKind,
    pub base: String,
    pub base_token: String,
    pub quote: String,
    pub quote_token: String,
    pub base_decimals: u32,
    pub quote_decimals: u32,
    /// Pool `fee()` in pips observed when resolving the market definition.
    pub fee: u32,
    /// Pool `unstakedFee()` in pips (portion skimmed from unstaked LPs; 0 means LPs keep 100%).
    pub unstaked_fee: u32,
    pub tick_spacing: i32,
    #[serde(default, skip_serializing_if = "is_false")]
    pub inverted: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl MarketDefinition {
    /// The part of the instrument ID after the dot.
    pub fn symbol(&self) -> &str {
        crate::market_rest::instrument_symbol(&self.instrument)
    }
}

/// What a Slipstream pool reports about itself at resolution time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChainPool {
    pub factory: String,
    pub token0: Token,
    pub token1: Token,
    pub fee: u32,
    pub unstaked_fee: u32,
    pub tick_spacing: i32,
}

/// Resolve a [`ChainPool`] into a canonical [`MarketDefinition`].
pub fn resolve(
    chain_id: u64,
    factory: &str,
    pool_address: &str,
    chain: &ChainPool,
) -> Result<MarketDefinition, String> {
    let pool = address_hex(
        &parse_contract_address(pool_address)
            .map_err(|error| format!("SLIPSTREAM pool address {pool_address:?}: {error}"))?,
    );
    if !chain.factory.eq_ignore_ascii_case(factory) {
        return Err(format!(
            "SLIPSTREAM pool {pool} was deployed by {}, not factory {factory}",
            chain.factory
        ));
    }
    if chain.tick_spacing <= 0 || chain.fee >= 1_000_000 || chain.unstaked_fee >= 1_000_000 {
        return Err(format!(
            "SLIPSTREAM pool {pool} has fee {}, unstakedFee {}, and tick spacing {}",
            chain.fee, chain.unstaked_fee, chain.tick_spacing
        ));
    }
    let suffix = u32::try_from(chain.tick_spacing)
        .map_err(|_| format!("SLIPSTREAM pool {pool} invalid tick spacing {}", chain.tick_spacing))?;
    let name = orient_pair(VENUE, chain_id, &chain.token0, &chain.token1, suffix)?;
    Ok(MarketDefinition {
        schema_version: DEFINITION_SCHEMA_VERSION,
        instrument: name.instrument,
        chain_id,
        factory: factory.to_ascii_lowercase(),
        pool_address: pool,
        kind: MarketKind::Spot,
        base: name.base,
        base_token: chain.token0.address.clone(),
        quote: name.quote,
        quote_token: chain.token1.address.clone(),
        base_decimals: chain.token0.decimals,
        quote_decimals: chain.token1.decimals,
        fee: chain.fee,
        unstaked_fee: chain.unstaked_fee,
        tick_spacing: chain.tick_spacing,
        inverted: name.inverted,
    })
}

/// Read pool metadata and verify `CLFactory.getPool(token0, token1, int24 tickSpacing)`.
pub async fn fetch_chain_pool(
    call: &impl ViewCall,
    factory: &str,
    pool_address: &str,
) -> Result<ChainPool, String> {
    let views = fetch_v3_pool_views(call, VENUE, pool_address).await?;
    let unstaked_raw = view(call, &views.pool_hex, "unstakedFee()", &[]).await?;
    let unstaked = word_u128(&unstaked_raw, 0, "unstakedFee()")?;
    let unstaked_fee = u32::try_from(unstaked)
        .map_err(|_| format!("unstakedFee() on {} is {unstaked}", views.pool_hex))?;
    let listed = word_address(
        &view(
            call,
            factory,
            "getPool(address,address,int24)",
            &[
                address_word(&views.token0),
                address_word(&views.token1),
                int_word(i128::from(views.tick_spacing)),
            ],
        )
        .await?,
        0,
        "getPool",
    )?;
    if listed != views.pool && address_hex(&views.deployer).eq_ignore_ascii_case(factory) {
        return Err(format!(
            "SLIPSTREAM factory {factory} lists {} for ({}, {}, ts={}), not {}",
            address_hex(&listed),
            address_hex(&views.token0),
            address_hex(&views.token1),
            views.tick_spacing,
            views.pool_hex,
        ));
    }
    Ok(ChainPool {
        factory: address_hex(&views.deployer),
        token0: fetch_token(call, views.token0).await?,
        token1: fetch_token(call, views.token1).await?,
        fee: views.fee,
        unstaked_fee,
        tick_spacing: views.tick_spacing,
    })
}

/// Look up and resolve the Slipstream pool at `pool_address` on `chain_id`.
pub async fn fetch_definition(
    call: &impl ViewCall,
    chain_id: u64,
    factory: &str,
    pool_address: &str,
) -> Result<MarketDefinition, String> {
    resolve(
        chain_id,
        factory,
        pool_address,
        &fetch_chain_pool(call, factory, pool_address).await?,
    )
}

#[cfg(test)]
#[path = "definition_tests.rs"]
mod tests;
