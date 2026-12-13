//! Multi-chain Uniswap v3 pool identity and storage layout.
//!
//! Each v3 pool is its own contract, deployed by the factory and named by its
//! address. Its state can be read at any block from its storage:
//! [`SLOT0_SLOT`] packs the price and tick, [`LIQUIDITY_SLOT`] holds the active
//! liquidity, and two mappings hold each tick's liquidity and the bitmap of
//! ticks some position starts or ends at (`UniswapV3Pool`'s layout).
pub mod definition;
pub mod oe;

use crate::evm::abi::{Word, int_word, uint_word};
use sha3::{Digest, Keccak256};

/// Uniswap's v3 factory on Monad mainnet (chain 143), as Uniswap's own
/// deployments list gives it.
/// Uniswap's v3 factory on Monad.
pub const MONAD_FACTORY: &str = "0x204faca1764b154221e35c0d20abb3c525710498";

/// Uniswap's v3 factory on chain `chain_id`.
pub fn factory(chain_id: u64) -> Result<&'static str, String> {
    let chain = crate::clmm::require_chain(definition::VENUE, chain_id)?;
    chain.univ3_factory.ok_or_else(|| {
        format!(
            "{} on chain {chain_id} ({}) has no default factory configured",
            definition::VENUE,
            chain.name
        )
    })
}

/// Storage slot indices for a Uniswap v3-compatible pool contract.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolStorageLayout {
    pub slot0: u128,
    pub liquidity: u128,
    pub ticks: u128,
    pub tick_bitmap: u128,
}

/// Vanilla Uniswap v3 pool storage slots (`UniswapV3Pool`).
pub const UNIV3_STORAGE: PoolStorageLayout = PoolStorageLayout {
    slot0: 0,
    liquidity: 4,
    ticks: 5,
    tick_bitmap: 6,
};

/// Aerodrome Slipstream (`CLPool`) storage slots on Base (`8453`)
/// (slots `11..14` hold gauge reward fields; `15` holds `stakedLiquidity`, `16` total active `liquidity`).
pub const BASE_SLIPSTREAM_STORAGE: PoolStorageLayout = PoolStorageLayout {
    slot0: 6,
    liquidity: 16,
    ticks: 17,
    tick_bitmap: 18,
};

/// Aerodrome Slipstream (`CLPool`) storage slots verified on Elysium (`99901`)
/// (`slot 12` holds `stakedLiquidity`; `slot 13` holds total active `liquidity`).
pub const ELYSIUM_SLIPSTREAM_STORAGE: PoolStorageLayout = PoolStorageLayout {
    slot0: 6,
    liquidity: 13,
    ticks: 14,
    tick_bitmap: 15,
};

/// `slot0`: `sqrtPriceX96` (160 bits), `tick` (24, signed), then oracle and
/// protocol-fee fields this venue does not read.
pub const SLOT0_SLOT: u128 = UNIV3_STORAGE.slot0;
/// `liquidity`, a `uint128`.
pub const LIQUIDITY_SLOT: u128 = UNIV3_STORAGE.liquidity;
/// `ticks`: `mapping(int24 => Tick.Info)`.
const TICKS_SLOT: u128 = UNIV3_STORAGE.ticks;
/// `tickBitmap`: `mapping(int16 => uint256)`.
const TICK_BITMAP_SLOT: u128 = UNIV3_STORAGE.tick_bitmap;

/// A storage slot as a word.
pub fn slot(index: u128) -> Word {
    uint_word(index)
}

fn keccak(words: &[Word]) -> Word {
    let mut hasher = Keccak256::new();
    for word in words {
        hasher.update(word);
    }
    hasher.finalize().into()
}

/// The slot holding the first word of `tick`'s `Tick.Info` in `ticks_slot`.
pub fn tick_slot_at(ticks_slot: u128, tick: i32) -> Word {
    keccak(&[int_word(i128::from(tick)), uint_word(ticks_slot)])
}

/// The slot holding tick bitmap word `word` in `bitmap_slot`.
pub fn tick_bitmap_slot_at(bitmap_slot: u128, word: i16) -> Word {
    keccak(&[int_word(i128::from(word)), uint_word(bitmap_slot)])
}

/// The slot holding the first word of `tick`'s `Tick.Info`: `liquidityGross`
/// in its low 128 bits and `liquidityNet` in its high.
pub fn tick_slot(tick: i32) -> Word {
    tick_slot_at(TICKS_SLOT, tick)
}

/// The slot holding tick bitmap word `word`: bit `b` is set when compressed
/// tick `word * 256 + b` (a tick divided by the spacing) has liquidity
/// referencing it.
pub fn tick_bitmap_slot(word: i16) -> Word {
    tick_bitmap_slot_at(TICK_BITMAP_SLOT, word)
}

/// The price and tick `slot0` packs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot0 {
    /// Big-endian, 20 bytes.
    pub sqrt_price_x96: [u8; 20],
    pub tick: i32,
}

impl Slot0 {
    pub fn decode(word: &Word) -> Self {
        let raw_tick =
            (u32::from(word[9]) << 16) | (u32::from(word[10]) << 8) | u32::from(word[11]);
        Self {
            sqrt_price_x96: word[12..].try_into().unwrap(),
            tick: ((raw_tick << 8) as i32) >> 8,
        }
    }

    pub fn is_initialized(&self) -> bool {
        self.sqrt_price_x96.iter().any(|byte| *byte != 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::evm::hex::decode_hex_data;

    /// The MON/USDC 0.3% pool's `slot0` storage word on mainnet, beside what
    /// its `slot0()` view returned at the same block.
    #[test]
    fn slot0_storage_unpacks_price_and_tick() {
        let word: Word =
            decode_hex_data("0x00010007080708015bfb123d0000000000000000000001a01f40634fbbd92af2")
                .unwrap()
                .try_into()
                .unwrap();
        let slot0 = Slot0::decode(&word);
        assert_eq!(
            hex::encode(slot0.sqrt_price_x96),
            "0000000000000000000001a01f40634fbbd92af2"
        );
        // `slot0()` returned tick 0x...fb123d.
        assert_eq!(slot0.tick, 0xfb123d - (1 << 24));
        assert!(slot0.is_initialized());
    }

    /// The bitmap word the price was in, read from storage at this slot and
    /// through `tickBitmap(int16)`, matched on mainnet.
    #[test]
    fn mappings_hash_their_key_with_their_slot() {
        let word = (-323_011_i32).div_euclid(60) >> 8;
        assert_eq!(word, -22);
        let mut expected = Keccak256::new();
        expected.update(int_word(-22));
        expected.update(uint_word(6));
        let expected: Word = expected.finalize().into();
        assert_eq!(tick_bitmap_slot(-22), expected);
    }
}
