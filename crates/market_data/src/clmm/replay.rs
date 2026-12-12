//! Concentrated-liquidity pool replay.
//!
//! Seeds the pool from the newest snapshot at or before the requested start,
//! then applies the archived events after that snapshot's block, drawing the
//! book with the same [`PoolBook`] the live stream publishes from.
use super::book::PoolBook;
use super::pool::PoolState;
use super::venue::{
    ClmmPool, ClmmProtocol, incremental_root, legacy_incremental_root, legacy_snapshot_root,
    read_snapshots, snapshot_root,
};
use crate::replay::continuation::ReplayContinuation;
use crate::replay::onchain::{OnchainReplay, Seeded, load_packets};
use crate::replay::recorded_markets::{RecordedMarket, recorded_market};
use crate::replay::segments::Segments;
use monte_core::{InstrumentId, Timestamp};
use monte_engine::{MarketDataPacket, MarketDataUpdate};
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

struct PoolReplay<P: ClmmProtocol> {
    market: P::Market,
    legacy_layout: bool,
}

impl<P: ClmmProtocol> OnchainReplay for PoolReplay<P> {
    type Row = P::Row;
    type Snapshot = P::Snapshot;
    type Book = PoolBook;
    /// Block, then the log's index within it: unique per row.
    type Position = (u64, u64);
    type Log = (i64, i64);

    const VENUE: &'static str = P::VENUE;

    fn incremental_root(&self, root: &Path) -> PathBuf {
        if self.legacy_layout {
            legacy_incremental_root::<P>(root, &self.market)
        } else {
            incremental_root::<P>(root, &self.market)
        }
    }

    fn read_rows<'s>(&self, segments: &'s mut Segments, path: &Path) -> Result<&'s [P::Row]> {
        segments
            .rows(path)
            .with_context(|| format!("invalid {} event row", P::VENUE))
    }

    fn newest_snapshot(&self, root: &Path, target_ns: i64) -> Result<Option<P::Snapshot>> {
        let dir = if self.legacy_layout {
            legacy_snapshot_root::<P>(root, &self.market)
        } else {
            snapshot_root::<P>(root, &self.market)
        };
        crate::onchain::files::newest_snapshot_at_or_before(
            &dir,
            target_ns,
            read_snapshots::<P>,
            P::snapshot_timestamp_ns,
        )
    }

    fn seed(&self, snapshot: P::Snapshot) -> Result<Seeded<PoolBook, Self::Position>> {
        let book = PoolBook::new(self.market.clmm(), P::from_snapshot(&snapshot)?)?;
        let timestamp_ns = P::snapshot_timestamp_ns(&snapshot);
        Ok(Seeded {
            snapshot: MarketDataUpdate::recorder_book_snapshot(
                book.book_snapshot(u64::try_from(timestamp_ns)?),
            ),
            book,
            timestamp_ns,
            // The snapshot already reflects every event through its block.
            position: (u64::try_from(P::snapshot_block(&snapshot))?, u64::MAX),
        })
    }

    /// With no snapshot there is no pool to apply events to: refused when
    /// any event needs applying (see [`Self::apply`]).
    fn empty_book(&self) -> PoolBook {
        PoolBook::new(self.market.clmm(), PoolState::empty()).expect("an empty pool draws")
    }

    fn row_timestamp_ns(row: &P::Row) -> i64 {
        P::row_timestamp_ns(row)
    }

    fn row_received_timestamp_ns(row: &P::Row) -> Option<i64> {
        P::row_received_timestamp_ns(row)
    }

    fn row_position(row: &P::Row) -> Self::Position {
        (P::row_block(row) as u64, P::row_log_index(row) as u64)
    }

    fn row_log(row: &P::Row) -> Self::Log {
        (P::row_block(row), P::row_log_index(row))
    }

    fn apply(book: &mut PoolBook, row: P::Row) -> Result<Vec<MarketDataUpdate>> {
        if book.pool().is_empty() {
            bail!(
                "{} has no snapshot at or before its events: a pool cannot replay from nothing",
                book.market().instrument
            );
        }
        let (event, ctx) = P::from_row(&row)?;
        book.apply(&P::change(&event)?, &ctx)
    }
}

fn instrument_chain_segment(instrument: &InstrumentId) -> Option<&str> {
    let mut parts = instrument.as_str().split('.');
    let _venue = parts.next()?;
    let chain = parts.next()?;
    let symbol = parts.next()?;
    if symbol.is_empty() || parts.next().is_some() || chain.parse::<u64>().is_err() {
        return None;
    }
    Some(chain)
}

/// The pool `instrument` names, from its market directory's newest segment
/// header. Checks `<root_dir>/<chain_id>/incremental/` first, then falls back
/// to the legacy `<root_dir>/incremental/` layout.
fn market<P: ClmmProtocol>(root: &Path, instrument: &InstrumentId) -> Result<(P::Market, bool)> {
    let venue = P::VENUE;
    let venue_root = root.join(P::ROOT_DIR);
    let mut searched = Vec::new();
    if let Some(chain) = instrument_chain_segment(instrument) {
        let scoped = venue_root.join(chain).join("incremental");
        if let Some((_, recorded)) =
            recorded_market::<P::Definition, serde_json::Value>(&scoped, instrument.as_str())?
        {
            return match recorded {
                RecordedMarket::Definition(definition) => Ok((P::market(&definition)?, false)),
                RecordedMarket::Legacy(_) => {
                    bail!("{venue} {instrument} has a sidecar, but every {venue} segment has a header")
                }
            };
        }
        searched.push(scoped.display().to_string());
    }
    let legacy = venue_root.join("incremental");
    if let Some((_, recorded)) =
        recorded_market::<P::Definition, serde_json::Value>(&legacy, instrument.as_str())?
    {
        return match recorded {
            RecordedMarket::Definition(definition) => Ok((P::market(&definition)?, true)),
            RecordedMarket::Legacy(_) => {
                bail!("{venue} {instrument} has a sidecar, but every {venue} segment has a header")
            }
        };
    }
    searched.push(legacy.display().to_string());
    bail!(
        "no {venue} pool recorded under {} for instrument {instrument}",
        searched.join(" or ")
    )
}

/// The packets `instrument`'s pool replays over `start_ns..end_ns`.
pub(crate) fn load_pool_packets<P: ClmmProtocol>(
    root: &Path,
    instrument: &InstrumentId,
    start_ns: Timestamp,
    end_ns: Timestamp,
    require_end_coverage: bool,
    continuation: Option<&mut ReplayContinuation>,
) -> Result<Vec<MarketDataPacket>> {
    let (market, legacy_layout) = market::<P>(root, instrument)?;
    let venue = PoolReplay::<P> {
        market,
        legacy_layout,
    };
    load_packets(
        &venue,
        root,
        instrument,
        start_ns,
        end_ns,
        require_end_coverage,
        continuation,
    )
}
