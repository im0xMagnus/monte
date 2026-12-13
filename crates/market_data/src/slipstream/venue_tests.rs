//! Slipstream recording -> Avro -> book replay tests (including inverted WHYPE/KNTQ
//! and dynamic swap fees).
use super::*;
use crate::clmm::book::PoolBook;
use crate::clmm::math::sqrt_price_x96_at_tick;
use crate::clmm::venue::{PoolStates, PoolVenue};
use crate::onchain::{BlockRef, HeldMarkets, OnchainVenue};
use crate::univ3::events::{burn_topic, mint_topic, swap_topic};
use monte_engine::MarketDataUpdate;

const WHYPE_KNTQ_POOL: &str = "0x5ecb73050f35d8bd67231512c3bef91ad0b3dcc7";
const ROUTER: &str = "0x000000000000000000000000fe31f71c1b106eac32f1a19239c9a9a72ddfb900";
const TICK: i32 = 58_413;
const L: i128 = 1_571_924_378_459_091_334_655_321;

fn word_int(value: i128) -> String {
    hex::encode(monte_venues::evm::abi::int_word(value))
}

fn tick_topic(tick: i32) -> String {
    format!("0x{}", word_int(i128::from(tick)))
}

fn swap_log(tick: i32, amount0: i128, amount1: i128, index: u64) -> RpcLog {
    let lower = sqrt_price_x96_at_tick(tick);
    let price = &lower + (sqrt_price_x96_at_tick(tick + 1) - &lower) / 2u32;
    let data = format!(
        "0x{}{}{:0>64x}{}{}",
        word_int(amount0),
        word_int(amount1),
        price,
        word_int(L),
        word_int(i128::from(tick)),
    );
    RpcLog {
        address: Some(WHYPE_KNTQ_POOL.to_owned()),
        topics: vec![
            swap_topic().to_owned(),
            ROUTER.to_owned(),
            ROUTER.to_owned(),
        ],
        data,
        block_number: "0x15eb000".to_owned(),
        transaction_index: format!("0x{index:x}"),
        log_index: format!("0x{index:x}"),
        transaction_hash: format!("0x{index:064x}"),
        block_hash: None,
        block_timestamp: None,
        removed: None,
        received_timestamp_ns: None,
    }
}

fn mint_log(lower: i32, upper: i32, amount: i128, index: u64) -> RpcLog {
    RpcLog {
        address: Some(WHYPE_KNTQ_POOL.to_owned()),
        topics: vec![
            mint_topic().to_owned(),
            ROUTER.to_owned(),
            tick_topic(lower),
            tick_topic(upper),
        ],
        data: format!(
            "0x{}{}{}{}",
            &ROUTER[2..],
            word_int(amount),
            word_int(1),
            word_int(1)
        ),
        block_number: "0x15eb000".to_owned(),
        transaction_index: format!("0x{index:x}"),
        log_index: format!("0x{index:x}"),
        transaction_hash: format!("0x{index:064x}"),
        block_hash: None,
        block_timestamp: None,
        removed: None,
        received_timestamp_ns: None,
    }
}

fn burn_log(lower: i32, upper: i32, amount: i128, index: u64) -> RpcLog {
    RpcLog {
        address: Some(WHYPE_KNTQ_POOL.to_owned()),
        topics: vec![
            burn_topic().to_owned(),
            ROUTER.to_owned(),
            tick_topic(lower),
            tick_topic(upper),
        ],
        data: format!("0x{}{}{}", word_int(amount), word_int(1), word_int(1)),
        block_number: "0x15eb000".to_owned(),
        transaction_index: format!("0x{index:x}"),
        log_index: format!("0x{index:x}"),
        transaction_hash: format!("0x{index:064x}"),
        block_hash: None,
        block_timestamp: None,
        removed: None,
        received_timestamp_ns: None,
    }
}

fn whype_kntq() -> SlipstreamMarket {
    SlipstreamMarket {
        chain_id: 99901,
        instrument: "SLIPSTREAM.99901.KNTQHYPE_200".to_owned(),
        symbol: "99901.KNTQHYPE_200".to_owned(),
        pool_address: WHYPE_KNTQ_POOL.to_owned(),
        base_decimals: 18,
        quote_decimals: 18,
        fee: 2168,
        unstaked_fee: 0,
        tick_spacing: 200,
        inverted: true,
    }
}

#[test]
fn inverted_aero_pool_applies_logs_and_keeps_uncrossed_book() {
    let rpc = EvmRpcClient::new("http://127.0.0.1:1".to_owned(), None, 1).unwrap();
    let mut venue = PoolVenue::<Slipstream>::new(
        99901,
        vec![whype_kntq()],
        vec!["{}".to_owned()],
        rpc,
    );

    let mut pool = PoolState::empty();
    pool.sqrt_price_x96 = sqrt_price_x96_at_tick(TICK);
    pool.tick = TICK;
    pool.dynamic_fee_pips = Some(2168);
    pool.unstaked_fee_pips = Some(100_000);
    pool.modify(51_200, 65_000, L).unwrap();
    let mut state = PoolStates::new(vec![PoolBook::new(whype_kntq().clmm(), pool).unwrap()]);
    let mut replayed = state.books()[0].clone();

    let at = BlockRef {
        number: 22_982_656,
        hash: format!("0x{:064x}", 22_982_656),
        timestamp_ns: 1_797_054_900_000_000_000,
    };

    let logs = vec![
        mint_log(57_000, 60_000, 100_000_000, 0),
        swap_log(TICK + 5, 1_000_000_000, -344_000_000_000, 1),
        burn_log(57_000, 60_000, 50_000_000, 2),
    ];
    let applied = venue
        .apply_block(&mut state, &at, &logs, &HeldMarkets::default())
        .unwrap();
    assert_eq!(applied.rows.len(), 3);
    let live: Vec<MarketDataUpdate> = applied.live.into_iter().map(|(_, update)| update).collect();
    assert!(live.iter().any(|u| u.as_trade_update().is_some()));

    let mut from_archive = Vec::new();
    for (_, row) in applied.rows {
        let row = row.resolve(&crate::slipstream::store::INCREMENTAL).unwrap();
        let row: crate::univ3::store::StoredEvent = apache_avro::from_value(&row).unwrap();
        let (event, ctx) = crate::slipstream::store::from_stored_row(&row).unwrap();
        from_archive.extend(replayed.apply(&event.change().unwrap(), &ctx).unwrap());
    }
    assert_eq!(from_archive, live);

    let snap_val = venue.snapshot(&state, 0, &at, at.timestamp_ns).unwrap().unwrap();
    let snap: crate::slipstream::store::StoredSnapshot = apache_avro::from_value(&snap_val).unwrap();
    assert_eq!(snap.fee, 2168);
    assert_eq!(snap.unstaked_fee, 100_000);

    let live_snap = venue.live_snapshot(&state, 0, at.timestamp_ns).unwrap();
    let book = live_snap.as_book_snapshot().unwrap();
    let best_bid = book.bids.first().unwrap().price;
    let best_ask = book.asks.first().unwrap().price;
    assert!(
        best_bid < best_ask,
        "book crossed: bid={best_bid} ask={best_ask}"
    );
}

#[test]
fn pool_of_requires_matching_pool_address() {
    let pools = vec![whype_kntq()];
    let mut matching = swap_log(TICK + 2, 1_000, -1_000, 1);
    assert_eq!(Slipstream::pool_of(&pools, &matching), Some(0));

    matching.address = Some("0x0000000000000000000000000000000000000001".to_owned());
    assert_eq!(Slipstream::pool_of(&pools, &matching), None);

    matching.address = None;
    assert_eq!(Slipstream::pool_of(&pools, &matching), None);
}

#[test]
fn pool_venue_scopes_archive_root_and_lock_by_chain() {
    let rpc = EvmRpcClient::new("http://127.0.0.1:1".to_owned(), None, 1).unwrap();
    let base =
        PoolVenue::<Slipstream>::new(8453, vec![whype_kntq()], vec!["{}".to_owned()], rpc.clone());
    let elysium = PoolVenue::<Slipstream>::new(99901, vec![whype_kntq()], vec!["{}".to_owned()], rpc);
    assert_eq!(base.archive_category().as_deref(), Some("8453"));
    assert_eq!(elysium.archive_category().as_deref(), Some("99901"));
    assert_eq!(
        base.archive_root(std::path::Path::new("/data")),
        std::path::PathBuf::from("/data/slipstream/8453")
    );
    assert_eq!(
        elysium.archive_root(std::path::Path::new("/data")),
        std::path::PathBuf::from("/data/slipstream/99901")
    );
    assert_eq!(base.legacy_archive_root(std::path::Path::new("/data")), None);
    assert_eq!(elysium.legacy_archive_root(std::path::Path::new("/data")), None);
}
