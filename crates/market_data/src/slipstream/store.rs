//! On-disk Avro format for Slipstream CLPools under `{root}/slipstream/{chain_id}/`:
//! - `incremental/{pool_address}/{YYYY}/{MM}/{DD}/{first}_{last}.avro`: pool events.
//! - `snapshot/{pool_address}/{YYYY}/{MM}/{DD}/{ts}_{ts}.avro`: minute pool state + fees.
//!
//! Shares event encoding with [`crate::univ3::store`] and records each
//! snapshot's dynamic `fee` and `unstakedFee`.
use crate::clmm::EventContext;
use crate::clmm::pool::PoolState;
use crate::univ3::events::PoolEvent;
use crate::univ3::store::{StoredEvent, StoredTick, from_stored_event, to_stored_event};
use anyhow::{Context, Result};
use apache_avro::Schema;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::LazyLock;

pub(crate) const INCREMENTAL_SCHEMA: &str =
    include_str!("../../schemas/slipstream_pool_event.avsc");
pub(crate) const SNAPSHOT_SCHEMA: &str =
    include_str!("../../schemas/slipstream_pool_snapshot.avsc");

pub(crate) static INCREMENTAL: LazyLock<Schema> =
    LazyLock::new(|| Schema::parse_str(INCREMENTAL_SCHEMA).expect("valid incremental schema"));
pub(crate) static SNAPSHOT: LazyLock<Schema> =
    LazyLock::new(|| Schema::parse_str(SNAPSHOT_SCHEMA).expect("valid snapshot schema"));

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct StoredSnapshot {
    pub snapshot_timestamp_ns: i64,
    pub block_number: i64,
    pub block_hash: String,
    pub sqrt_price_x96: String,
    pub tick: i32,
    pub liquidity: String,
    pub fee: i32,
    pub unstaked_fee: i32,
    pub ticks: Vec<StoredTick>,
}

pub(crate) fn to_stored_row(event: &PoolEvent, ctx: &EventContext) -> StoredEvent {
    to_stored_event(event, ctx)
}

pub(crate) fn from_stored_row(row: &StoredEvent) -> Result<(PoolEvent, EventContext)> {
    from_stored_event(row)
}

pub(crate) fn to_stored_snapshot(
    pool: &PoolState,
    default_fee: u32,
    default_unstaked_fee: u32,
    snapshot_timestamp_ns: i64,
    block_number: u64,
    block_hash: &str,
) -> Result<StoredSnapshot> {
    let fee = pool.dynamic_fee_pips.unwrap_or(default_fee);
    let unstaked_fee = pool.unstaked_fee_pips.unwrap_or(default_unstaked_fee);
    Ok(StoredSnapshot {
        snapshot_timestamp_ns,
        block_number: i64::try_from(block_number)?,
        block_hash: block_hash.to_owned(),
        sqrt_price_x96: pool.sqrt_price_x96.to_string(),
        tick: pool.tick,
        liquidity: pool.liquidity.to_string(),
        fee: i32::try_from(fee).context("Slipstream fee overflows i32")?,
        unstaked_fee: i32::try_from(unstaked_fee).context("Slipstream unstakedFee overflows i32")?,
        ticks: pool
            .net
            .iter()
            .map(|(tick, net)| StoredTick {
                tick: *tick,
                liquidity_net: net.to_string(),
            })
            .collect(),
    })
}

pub(crate) fn from_stored_snapshot(snapshot: &StoredSnapshot) -> Result<PoolState> {
    let mut net = BTreeMap::new();
    for tick in &snapshot.ticks {
        let value: i128 = tick
            .liquidity_net
            .parse()
            .context("invalid stored liquidityNet")?;
        if value != 0 {
            net.insert(tick.tick, value);
        }
    }
    let fee = u32::try_from(snapshot.fee).context("negative stored Slipstream fee")?;
    let unstaked_fee =
        u32::try_from(snapshot.unstaked_fee).context("negative stored Slipstream unstakedFee")?;
    Ok(PoolState {
        sqrt_price_x96: snapshot
            .sqrt_price_x96
            .parse()
            .context("invalid stored sqrtPriceX96")?,
        tick: snapshot.tick,
        liquidity: snapshot
            .liquidity
            .parse()
            .context("invalid stored liquidity")?,
        protocol_fee: 0,
        dynamic_fee_pips: Some(fee),
        unstaked_fee_pips: Some(unstaked_fee),
        net,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use num_bigint::BigUint;

    #[test]
    fn snapshot_round_trips_dynamic_and_unstaked_fees() {
        let pool = PoolState {
            sqrt_price_x96: "1469771148145943422030554732081".parse::<BigUint>().unwrap(),
            tick: 58413,
            liquidity: 1_571_924_378_459_091_334_655_321,
            protocol_fee: 0,
            dynamic_fee_pips: Some(2168),
            unstaked_fee_pips: Some(100_000),
            net: BTreeMap::from([(58200, 100), (58600, -100)]),
        };
        let row = to_stored_snapshot(&pool, 0, 0, 42, 22_984_265, "0xdead").unwrap();
        assert_eq!((row.fee, row.unstaked_fee), (2168, 100_000));
        let val = apache_avro::to_value(&row).unwrap().resolve(&SNAPSHOT).unwrap();
        let back: StoredSnapshot = apache_avro::from_value(&val).unwrap();
        assert_eq!(back, row);
        assert_eq!(from_stored_snapshot(&back).unwrap(), pool);
    }
}
