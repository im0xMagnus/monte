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

pub(crate) async fn read_pool(
    rpc: &EvmRpcClient,
    market: &SlipstreamMarket,
    block: &JsonValue,
    half_width: Option<i32>,
) -> Result<PoolState> {
    let pool = market.pool_address.as_str();
    let layout = monte_venues::slipstream::storage(market.chain_id).map_err(|err| anyhow!(err))?;
    let mut state = crate::univ3::chain::read_pool_storage(
        rpc,
        "SLIPSTREAM",
        pool,
        layout,
        market.tick_spacing,
        block,
        half_width,
    )
    .await?;
    let views = RpcViews::new(rpc.clone(), block.clone());
    let fee_raw = view(&views, pool, "fee()", &[])
        .await
        .map_err(|err| anyhow!("SLIPSTREAM pool {pool} fee() at {block}: {err}"))?;
    let fee = word_u128(&fee_raw, 0, "fee()").map_err(|err| anyhow!(err))?;
    let fee = u32::try_from(fee)
        .ok()
        .filter(|fee| *fee < monte_venues::univ4::PIPS_DENOMINATOR)
        .ok_or_else(|| anyhow!("SLIPSTREAM pool {pool} fee()={fee} out of range"))?;
    let unstaked_raw = view(&views, pool, "unstakedFee()", &[])
        .await
        .map_err(|err| anyhow!("SLIPSTREAM pool {pool} unstakedFee() at {block}: {err}"))?;
    let unstaked = word_u128(&unstaked_raw, 0, "unstakedFee()").map_err(|err| anyhow!(err))?;
    let unstaked = u32::try_from(unstaked)
        .ok()
        .filter(|unstaked| *unstaked < monte_venues::univ4::PIPS_DENOMINATOR)
        .ok_or_else(|| anyhow!("SLIPSTREAM pool {pool} unstakedFee()={unstaked} out of range"))?;
    state.dynamic_fee_pips = Some(fee);
    state.unstaked_fee_pips = Some(unstaked);
    Ok(state)
}
