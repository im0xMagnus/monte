# Market Data

Market data is the first stage of the Engine pipeline: raw venue messages are
normalized into packets and applied to one in-memory order book (**`Feed`**) per
instrument (holding current bids, asks, recent trades, and a validity flag),
which Signals then read. Replay and live trading share this exact path, so
signal sampling, simulation, and live strategies see the same book state.

> **New to order books?** See
> [What Is an Order Book?](../trading-primer.md#1-what-is-an-order-book) for a
> quick visual intro to bids, asks, spreads, BBO, and L2 vs. L3 books.

- **One normalized format across venues:** every instrument is named
  `VENUE.SYMBOL` and delivered as normalized `MarketDataPacket`s.
- **Two venue book models:** centralized venues send throttled aggregate price
  levels with trades on a separate stream; on-chain venues send individual order
  changes on block time.
- **Automatic book corrections:** the Engine applies leading trades to level
  books where trades arrive ahead of book updates, and removes stale orders from
  order-by-order books when later evidence contradicts them.
- **Clock by mode:** live trading runs on the strategy process's receive time;
  replay runs on the recorder's receive time (or block time for backfilled
  on-chain data).
- **Feed validity gates trading:** while any configured feed is unseeded, stale,
  crossed, or gapped, the strategy cancels open orders and does not trade until
  all feeds are valid again.

Packets and updates: [Market Update Types](../architecture/market-update-types.md).
Seeding a book: [Market Data Feeds](../architecture/market-data-feeds.md).
Per-venue detail: [Venue Book Messages](../architecture/venue-book-messages.md).
Inspecting a book: [Feed Replay](../core-workflow/feed-replay.md).

## Contents

- [Venue Feed Models](#venue-feed-models)
- [Which Clock A Packet Runs On](#which-clock-a-packet-runs-on)
- [How Much Book The Engine Keeps](#how-much-book-the-engine-keeps)
- [When A Feed Is Invalid](#when-a-feed-is-invalid)
- [Adjusting Books for Trades](#adjusting-books-for-trades)
- [Removing Stale Orders in Order-by-Order Sources](#removing-stale-orders-in-order-by-order-sources)

## Venue Feed Models

The feed model decides how book and trades relate in time, which drives the
corrections below.

| | Coalesced level books | Order-by-order books |
| --- | --- | --- |
| Venues | Binance, Bitget, Bybit, CDC, Coinbase, Databento (`mbp-1`, `cmbp-1`, `mbp-10`), Gate, HelloTrade, Hyperliquid, Kraken, KuCoin, Lighter, OKX, Polymarket, Pyth Pro, Upbit; and SLIPSTREAM, UNIV3, and UNIV4, whose levels are drawn from each pool's liquidity on chain | Crystal, KURU2, Perpl, Databento MBO (`XNAS.DBMBO.*`, `ARCX.DBMBO.*`, `BATS.DBMBO.*`, `XNYS.DBMBO.*`, `EDGX.DBMBO.*`), and Kuru (retired; archived data only) |
| Book | Aggregate price levels, sent on a cadence | Rebuilt from each order's create, change, cancel, and fill, from finalized blocks |
| Trades | A separate stream, so a trade can arrive before the book update it causes | Carried with the order change they cause |
| Cadence | Fixed throttle, such as 100 ms | Block time |
| Correction | [Adjust books for trades](#adjusting-books-for-trades) | [Remove stale orders](#removing-stale-orders-in-order-by-order-sources) |

- **A level book arrives two ways:** a full image of the top of the book in
  every message, or one image followed by level updates.
- **Hyperliquid is a variant.** Its `l2` stream refreshes 20 levels a side
  every ~540 ms (initial venue snapshot plus diffs, materialized into `L2Book`
  rows; legacy `l2Book` before 2026-12-09 refreshed every ~5.4 s), while `bbo`
  updates the top of book on every block that changes it.
- **Some venue trades never printed on the book,** such as zero-price
  records. The normalizer drops them, so replay and live agree; see
  [Trades](../architecture/venue-book-messages.md#trades).

## Which Clock A Packet Runs On

- **Live:** the time the strategy process received the packet. It never steps
  back, and the same time drives signals, cycles, action records, and feed age
  checks.
- **Replay:** the time the recorder received the data, assuming the strategy
  would have received it then.
- **Backfilled on-chain data** has no receive time, so it replays on block
  time.
- **Replay cannot reproduce the trip from recorder to strategy,** so packets
  replay slightly earlier than live saw them, and feeds recorded on different
  hosts can interleave differently.

Why receive time rather than venue time, on-chain restamping, and feed age
are in [Timestamps](timestamps.md).

## How Much Book The Engine Keeps

- **Deep level venues are capped at `max_book_depth_bps`** from the midpoint,
  200 bps by default (Binance, Bitget, Bybit, CDC, Coinbase, Gate, Kraken,
  KuCoin, Lighter, OKX,
  SLIPSTREAM, UNIV3, UNIV4); see [Feed settings](strategies/config.md#feed-settings).
  Venues often send far deeper books; see
  [How far a book reaches](../architecture/venue-book-messages.md#how-far-a-book-reaches).
- **Shallow or bounded-range level venues** (HelloTrade, Hyperliquid,
  Polymarket, Upbit) are not capped, but wait for a book image.
- **Databento** is not capped and applies no trade to its book; non-MBO
  Databento feeds do not wait for a book image, while Databento MBO
  (`XNAS.DBMBO.*`, `ARCX.DBMBO.*`, `BATS.DBMBO.*`, `XNYS.DBMBO.*`, `EDGX.DBMBO.*`) waits for a snapshot like other order-by-order venues.
- **Pyth Pro** is like non-MBO Databento: `SourceExchange::Other`, not
  capped, no trades, and no wait for a book image, since every fresh quote
  is one.

## When A Feed Is Invalid

While any feed in a strategy's config is invalid, the strategy evaluates no
Actor and sends no new order. It keeps its mode, and requotes as soon as every
feed is valid again.

| Case | Becomes invalid when | Becomes valid when | Open orders |
| --- | --- | --- | --- |
| Not yet seeded | At startup | A snapshot arrives, or 30 level updates do | None yet |
| Stale (live only) | Data arrives more than 30 s old, or nothing arrives for 30 s (90 s on chain) | Data arrives less than 2 s old | Canceled |
| Crossed | Best bid is above best ask | An update uncrosses it | Canceled |
| Gapped (live only) | The publisher sequence skips | 10 s later | Canceled |

Each case's recovery, where validity shows in status and logs, and the gaps
it does not catch: [Feed Validity](../architecture/feed-validity.md).

## Adjusting Books for Trades

**Why.** On a level venue a trade print is effectively real time, but the
book that reflects it comes only with the next throttled update. In between,
signals would see liquidity the trade already took. Applying the trade to the
local book closes that gap.

**Behavior.** `MarketDataEngine` applies the trade to the feed's book before
dispatching the trade callback:

- **A trade reduces its level.** A buy reduces the ask at the trade price, a
  sell the bid, clamped at zero.
- **A trade clears every level it printed through,** whatever its size: with
  the best offer at 100, a buy at 101 removes all offers at 100. This is the
  [order-by-order trade rule](#removing-stale-orders-in-order-by-order-sources)
  applied to levels, so it also removes any bid above or ask below the trade.
  These removals are expected here, so they are not logged.
- **A changed book gets a synthetic book callback** after the trade callback,
  so book subscribers refresh from the cleaned `Feed`. Its `FeedBookUpdate`
  has `is_synthetic = true` and `update = None`; skip synthetic updates
  before reading `update`.
- **Signal sampling counts it as a book update** in the trade's packet. A
  trade that moves the BBO counts as a BBO change. The venue's next book
  message is still the next source-of-truth update.

**Where it applies** (`SourceExchange::trades_lead_the_book`):

| Applies | Venues | Why |
| --- | --- | --- |
| On | Binance, Bitget, Bybit, CDC, HelloTrade, Kraken, Lighter, OKX | Trades reliably lead the matching book reduction |
| Off | Coinbase, Gate, Hyperliquid, KuCoin, Polymarket, Upbit | The leading-trade pattern is less consistent, or the book already leads trades (Polymarket) |
| Off | Pyth Pro | Resolves to `SourceExchange::Other`, and publishes no trades |
| Off | Databento | Non-MBO resolves to `SourceExchange::Other` and MBO to `SourceExchange::DatabentoMbo`; neither applies trades to its book |
| Not needed | Crystal, KURU2, Perpl, Kuru | Order updates already carry the book change |
| Not needed | SLIPSTREAM, UNIV3, UNIV4 | Each swap's level changes follow its trade in the same packet |

The timing evidence is in
[Handling Leading Trades](../analysis/leading-trades.md).

## Removing Stale Orders in Order-by-Order Sources

Order-by-order venues rebuild the book from events. A missed cancel would
leave a phantom order forever, since the venue never resends its book. So
every consumer's feed infers and removes such orders from later evidence:

- **A trade at P** removes all bids above P and all offers below P, whatever
  its side. For a fill of a known maker order, P is the maker's resting price.
- **An order left resting at P** removes the crossed side: an offer at P
  removes bids above P, a bid at P removes offers below P.
- **Example:** a trade or new offer at 100 removes bids at 101 and 102 but
  keeps bids at 100 and below.

Replay, live, the exchange simulator, and recorders' book snapshots all apply
the same rule. Level venues get a parallel rule from their own deltas. The
full rule, its exceptions, and the log lines are in
[Removal of stale orders and levels](../architecture/market-update-types.md#removal-of-stale-orders-and-levels).
