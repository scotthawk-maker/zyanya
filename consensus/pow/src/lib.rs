// public for benchmarks
#[doc(hidden)]
pub mod matrix;
#[cfg(feature = "wasm32-sdk")]
pub mod wasm;
#[doc(hidden)]
pub mod xoshiro;

use std::cmp::max;

use crate::matrix::Matrix;
use spectrex::astrobwtv3;
use zyanya_consensus_core::{hashing, header::Header, BlockLevel};
use zyanya_hashes::PowHash;
use zyanya_math::Uint256;

/// State is an intermediate data structure with pre-computed values to speed up mining.
pub struct State {
    pub(crate) matrix: Matrix,
    pub(crate) target: Uint256,
    // PRE_POW_HASH || TIME || 32 zero byte padding; without NONCE
    pub(crate) hasher: PowHash,
}

impl State {
    #[inline]
    pub fn new(header: &Header) -> Self {
        let target = Uint256::from_compact_target_bits(header.bits);
        // Zero out the time and nonce.
        let pre_pow_hash = hashing::header::hash_override_nonce_time(header, 0, 0);
        // PRE_POW_HASH || TIME || 32 zero byte padding || NONCE
        let hasher = PowHash::new(pre_pow_hash, header.timestamp);
        let matrix = Matrix::generate(pre_pow_hash);

        Self { matrix, target, hasher }
    }

    #[inline]
    #[must_use]
    /// PRE_POW_HASH || TIME || 32 zero byte padding || NONCE
    pub fn calculate_pow(&self, nonce: u64) -> Uint256 {
        // Hasher already contains PRE_POW_HASH || TIME || 32 zero byte padding; so only the NONCE is missing
        let hash = self.hasher.clone().finalize_with_nonce(nonce);
        let bwt_hash = astrobwtv3::astrobwtv3_hash(&hash.as_bytes());
        let hash = self.matrix.heavy_hash(bwt_hash.into());
        Uint256::from_le_bytes(hash.as_bytes())
    }

    #[inline]
    #[must_use]
    pub fn check_pow(&self, nonce: u64) -> (bool, Uint256) {
        let pow = self.calculate_pow(nonce);
        // The pow hash must be less or equal than the claimed target.
        (pow <= self.target, pow)
    }
}

pub fn calc_block_level(header: &Header, max_block_level: BlockLevel) -> BlockLevel {
    let (block_level, _) = calc_block_level_check_pow(header, max_block_level);
    block_level
}

pub fn calc_block_level_check_pow(header: &Header, max_block_level: BlockLevel) -> (BlockLevel, bool) {
    if header.parents_by_level.is_empty() {
        return (max_block_level, true); // Genesis has the max block level
    }

    let state = State::new(header);
    let (passed, pow) = state.check_pow(header.nonce);
    let block_level = calc_level_from_pow(pow, max_block_level);
    (block_level, passed)
}

pub fn calc_level_from_pow(pow: Uint256, max_block_level: BlockLevel) -> BlockLevel {
    let signed_block_level = max_block_level as i64 - pow.bits() as i64;
    max(signed_block_level, 0) as BlockLevel
}

#[cfg(test)]
mod tests {
    use super::*;
    use spectrex::astrobwtv3;
    use zyanya_consensus_core::{config::params::TESTNET_GENESIS, header::Header, hashing, Hash};
    use zyanya_hashes::PowHash;

    const VECTORS_JSON: &str = include_str!("../../../docs/astrobwtv3_vectors.json");

    fn hex_encode(bytes: &[u8]) -> String {
        let mut s = String::with_capacity(bytes.len() * 2);
        for b in bytes {
            use std::fmt::Write;
            let _ = write!(&mut s, "{:02x}", b);
        }
        s
    }

    fn assert_json_contains(key: &str, value: &str) {
        let needle = format!("\"{}\": \"{}\"", key, value);
        assert!(VECTORS_JSON.contains(&needle), "docs/astrobwtv3_vectors.json missing expected entry: {}", needle);
    }

    #[test]
    fn test_astrobwtv3_and_pow_vectors() {
        // 1. Raw AstroBWTv3 vectors
        let raw0_in = [0u8; 32];
        let raw0_out = astrobwtv3::astrobwtv3_hash(&raw0_in);
        assert_eq!(
            hex_encode(&raw0_out),
            "481071260af5456a81fc11fbc0f484a777a5cadcf891af1b8422b41e2da73d19"
        );
        assert_json_contains("astrobwtv3_hash_hex", &hex_encode(&raw0_out));

        let mut raw1_in = [0u8; 32];
        for (i, b) in raw1_in.iter_mut().enumerate() {
            *b = i as u8;
        }
        let raw1_out = astrobwtv3::astrobwtv3_hash(&raw1_in);
        assert_eq!(
            hex_encode(&raw1_out),
            "11cd306416df0daa4b24080a2862141c46585dbb324ce891bb2c272729d04445"
        );
        assert_json_contains("astrobwtv3_hash_hex", &hex_encode(&raw1_out));

        // 2. Testnet genesis header components
        let tn_gen = Header::from(&TESTNET_GENESIS);
        let tn_pre = hashing::header::hash_override_nonce_time(&tn_gen, 0, 0);
        let tn_pow_in = PowHash::new(tn_pre, tn_gen.timestamp).finalize_with_nonce(tn_gen.nonce);
        let tn_bwt = astrobwtv3::astrobwtv3_hash(&tn_pow_in.as_bytes());
        let tn_state = State::new(&tn_gen);
        let tn_heavy = tn_state.matrix.heavy_hash(tn_bwt.into());
        let (tn_passes, tn_pow) = tn_state.check_pow(tn_gen.nonce);
        assert!(!tn_passes);
        assert_eq!(calc_block_level_check_pow(&tn_gen, 250), (250, true));
        assert_eq!(
            tn_pre.to_string(),
            "d26933b553be9faefb355c3784f6d6f79abc359e4b05751582d0236b825023c2"
        );
        assert_eq!(
            tn_pow_in.to_string(),
            "f6e809b838cef06a55e771fa46082f63b396bbe4100c4f42196cee5248340c71"
        );
        assert_eq!(
            hex_encode(&tn_bwt),
            "03caf2b2d6bb77ffc28edc518b9d79fc134ec1075a80e4b593da2b6b067ab1b3"
        );
        assert_eq!(
            tn_heavy.to_string(),
            "9b10f7148e915f31c1995cfc544e88bb030890b20e35a49a5f7f6783b4ce21ba"
        );
        assert_json_contains("pre_pow_hash_hex", &tn_pre.to_string());
        assert_json_contains("heavy_hash_hex", &tn_heavy.to_string());
        assert_json_contains("pow_u256_be_hex", &hex_encode(&tn_pow.to_be_bytes()));

        // 3. Deterministic non-genesis parented header end-to-end pipeline
        let ng = Header::new_finalized(
            0,
            vec![vec![Hash::from_bytes([0x11; 32])]],
            Hash::from_bytes([0x22; 32]),
            Hash::from_bytes([0x33; 32]),
            Hash::from_bytes([0x44; 32]),
            1_770_000_001_000,
            0x207f_ffff,
            42,
            1,
            123456.into(),
            1,
            Hash::from_bytes([0x55; 32]),
        );
        let ng_pre = hashing::header::hash_override_nonce_time(&ng, 0, 0);
        let ng_pow_in = PowHash::new(ng_pre, ng.timestamp).finalize_with_nonce(ng.nonce);
        let ng_bwt = astrobwtv3::astrobwtv3_hash(&ng_pow_in.as_bytes());
        let ng_state = State::new(&ng);
        let ng_heavy = ng_state.matrix.heavy_hash(ng_bwt.into());
        let (ng_passes, ng_pow) = ng_state.check_pow(ng.nonce);
        assert!(ng_passes);
        assert!(ng_pow <= ng_state.target);
        assert_eq!(calc_block_level_check_pow(&ng, 250), (0, true));
        assert_eq!(
            ng.hash.to_string(),
            "48eeddf8f3ef3d160b97b8eada5354ed18de23782698b97f17ebb135debf47a2"
        );
        assert_eq!(
            ng_pre.to_string(),
            "5c390a58bb0ead6e713d8bfd8bad4166e5e62c40318d8e0696a844f2b16b4260"
        );
        assert_eq!(
            ng_pow_in.to_string(),
            "5e4d1f2a55c39ec4df28d94b9ba7697c58d379f4e5ef4e756e55559388bf49a7"
        );
        assert_eq!(
            hex_encode(&ng_bwt),
            "0e3d0c7b60ca1b6248f4bf245d3606f5f8a4e7d1b96463685e07e9345a9f6d23"
        );
        assert_eq!(
            ng_heavy.to_string(),
            "5ab6d49d9be6fc6d2f3e7e3bddd1b1ab06649bd61536bac47e653c36f1d28348"
        );
        assert_eq!(
            hex_encode(&ng_pow.to_be_bytes()),
            "4883d2f1363c657ec4ba3615d69b6406abb1d1dd3b7e3e2f6dfce69b9dd4b65a"
        );
        assert_json_contains("header_hash_hex", &ng.hash.to_string());
        assert_json_contains("pow_input_hash_hex", &ng_pow_in.to_string());
        assert_json_contains("astrobwtv3_hash_hex", &hex_encode(&ng_bwt));
        assert_json_contains("heavy_hash_hex", &ng_heavy.to_string());
        assert_json_contains("pow_u256_be_hex", &hex_encode(&ng_pow.to_be_bytes()));
    }
}
