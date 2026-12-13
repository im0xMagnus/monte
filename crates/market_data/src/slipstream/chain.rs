//! Reading a Slipstream pool's whole state from the chain via
//! [`crate::univ3::chain::read_pool_storage`] (with chain-specific storage
//! layout) plus instantaneous `fee()` and `unstakedFee()`.
use super::SlipstreamMarket;
use crate::clmm::pool::PoolState;
use crate::evm_rpc::EvmRpcClient;
use crate::onchain::resolve::RpcViews;
use anyhow::{Result, anyhow};
use monte_venues::evm::market_definition::{view, word_u128};
use serde_json::Value as JsonValue;

fn parse_fee(
    raw: Result<Vec<u8>, String>,
    pool: &str,
    block: &JsonValue,
    method: &str,
) -> Result<u32> {
    let bytes = raw.map_err(|err| anyhow!("SLIPSTREAM pool {pool} {method} at {block}: {err}"))?;
    let value = word_u128(&bytes, 0, method).map_err(|err| anyhow!(err))?;
    u32::try_from(value)
        .ok()
        .filter(|v| *v <= monte_venues::univ4::PIPS_DENOMINATOR)
        .ok_or_else(|| anyhow!("SLIPSTREAM pool {pool} {method}={value} out of range"))
}

pub(crate) async fn read_fees(
    rpc: &EvmRpcClient,
    pool: &str,
    block: &JsonValue,
) -> Result<(u32, u32)> {
    let views = RpcViews::new(rpc.clone(), block.clone());
    let (fee_raw, unstaked_raw) = tokio::join!(
        view(&views, pool, "fee()", &[]),
        view(&views, pool, "unstakedFee()", &[]),
    );
    let fee = parse_fee(fee_raw, pool, block, "fee()")?;
    let unstaked = parse_fee(unstaked_raw, pool, block, "unstakedFee()")?;
    Ok((fee, unstaked))
}

pub(crate) async fn read_pool(
    rpc: &EvmRpcClient,
    market: &SlipstreamMarket,
    block: &JsonValue,
    half_width: Option<i32>,
) -> Result<PoolState> {
    let pool = market.pool_address.as_str();
    let layout = monte_venues::slipstream::storage(market.chain_id).map_err(|err| anyhow!(err))?;
    let (state_res, fees_res) = tokio::join!(
        crate::univ3::chain::read_pool_storage(
            rpc,
            "SLIPSTREAM",
            pool,
            layout,
            market.tick_spacing,
            block,
            half_width,
        ),
        read_fees(rpc, pool, block),
    );
    let mut state = state_res?;
    let (fee, unstaked) = fees_res?;
    state.dynamic_fee_pips = Some(fee);
    state.unstaked_fee_pips = Some(unstaked);
    Ok(state)
}
