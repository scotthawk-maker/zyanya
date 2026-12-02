# Decision memo: mainnet `max_block_level` (2026-12-02)

Branch: `mainnet-block-level` (based on `main`, local only, not pushed).
Decision owner: Shawn. This memo recommends a value. It does not decide.

## Problem

- `consensus/pow/src/lib.rs` `calc_level_from_pow`: `level = max(max_block_level - bits(pow), 0)`.
- Mainnet (`consensus/core/src/config/params.rs`, `MAINNET_PARAMS`) uses 225. Testnet uses 250 since 830b219.
- Mainnet genesis bits `0x2001f649` give a target of about 2^249.
- Zyanya is CPU-mined (AstroBWTv3) at 1 BPS. Target bits T is about 256 - log2(hashrate in H/s).
- Base level b = max_block_level - T. Every block has level >= b. A block reaches level b+k with chance 2^-k.
- With 225 and T = 236..249, b is -11..-24. Almost every block is level 0.
- The pruning proof needs `pruning_proof_m` (1000) blocks per level. Empty upper levels force the proof down to level 0.
- Result: the proof holds the whole pruning window or history. This is the 2026-11-24 testnet failure (5.98M headers, IBD timeouts).

## Why Kaspa uses 225

- Kaspa mainnet (kHeavyHash, ASICs) runs about 1 EH/s at 10 BPS. That is about 2^56 hashes per block, so T is about 200.
- b = 225 - 200 = 25. Levels 25 and up hold a halving series of blocks. The proof stays small.
- Kaspa and Spectre testnets run at low difficulty and use 250 for the same reason as Zyanya testnet.
- The value must track the expected pow size. It is not a property of the hash function itself.

## Level base b by network hashrate

| Hashrate (1 BPS) | T (bits) | b with 225 | b with 250 | b with 254 |
|---|---|---|---|---|
| 128 H/s (genesis target) | 249 | -24 | 1 | 5 |
| 1 MH/s | 236 | -11 | 14 | 18 |
| 1 GH/s | 226 | -1 | 24 | 28 |

A healthy b is about 1..30. Level 1 at 1 MH/s with 225 gets about 1 block in 4096. That is about 45 blocks per pruning depth (185798), far below m = 1000.

## Options

1. Keep 225. Proof degenerates to level 0 until hashrate passes about 2 GH/s. Not viable for a CPU chain.
2. 250 (recommended). Healthy b from genesis to about 1 GH/s. Matches testnet, so testnet results transfer to mainnet.
3. 254 (hard ceiling). `zyanyad/src/daemon.rs:390` computes `max_block_level + 1` as u8, so 255 overflows. 254 adds headroom for tiny hashrate only. Headers carry parents for more levels.
4. Any value above 250 has no benefit while T stays below 250.

## Recommendation

250. It gives b >= 1 at the genesis target and b near Kaspa's 25 at 1 GH/s. It is the value testnet now runs and was proven on.

## Safety before genesis

- No mainnet chain exists (`docs/NETWORK.md`: mainnet seeds "announced at launch"). A change now breaks no node.
- The value is consensus-critical. After launch, a change needs a hard fork and a resync.
- The genesis header is not affected. Genesis takes `max_block_level` at run time (`calc_block_level_check_pow`).
- The genesis hash does not depend on this value. No genesis regeneration is needed.
- `pruning_proof_m` (1000), `MAX_WORK_LEVEL` (128) and `level_work` need no change. `level_work` uses `256 - max_block_level`, and that stays valid.
- `consensus/src/processes/difficulty.rs` `test_target_levels` hard-codes 225 locally. It tests the formula, not mainnet. It still passes.

## Change on the branch

- `MAINNET_PARAMS.max_block_level`: 225 -> 250, with a comment.
- `test_mainnet_params_and_zero_premine_genesis` asserts 250.
- `cargo test -p zyanya-consensus-core --lib`: 24 passed, 1 ignored. `cargo test -p zyanya-pow`: 3 passed.

## Risk

- Low before genesis. The same value already runs on testnet.
- Headers grow with b. At b = 24 each header lists parents for about 25 levels, as Kaspa mainnet does.
- If hashrate ever passes about 2^40 H/s, b exceeds 34 and headers grow further. That needs a planned fork, not a launch change.
- Not checked: a full sync and prune of a mainnet-params devnet. Shawn should decide if that run is a launch gate.

## Questions for Shawn

1. Shawn approves 250, or picks another value.
2. Shawn decides if a mainnet-params devnet sync-and-prune run is a launch gate.
