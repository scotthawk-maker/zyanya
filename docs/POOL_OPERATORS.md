# Zyanya Mining Pool Operator Specification

> **Network Launch Status:** Testnet-10 and Devnet are available for pool integration testing. **Mainnet is NOT open and no genesis date has been announced.** Mainnet values below come from `consensus/core/src/config/params.rs` so pool software can prepare in advance.

This document specifies Zyanya's exact consensus Proof-of-Work pipeline, coinbase reward and maturity rules, node gRPC template API, Stratum v1 wire protocol used by `zyanya-miner`, and deployment instructions for `zyanya-stratum-bridge`.

---

## 1. Network Parameters & Ports

All constants below are verified against `consensus/core/src/config/params.rs`, `consensus/core/src/config/genesis.rs`, and `consensus/core/src/network.rs`.

| Parameter | Mainnet | Testnet-10 (`--testnet`) | Testnet-11 (`--testnet --netsuffix=11`) | Devnet (`--devnet`) |
| :--- | :--- | :--- | :--- | :--- |
| Network Name | `zyanya-mainnet` | `zyanya-testnet-10` | `zyanya-testnet-11` | `zyanya-devnet` |
| Network Magic | `0x5A59414E` (`ZYAN`) | `0x5A594E54` (`ZYNT`) | `0x5431314E` (`T11N`) | `0x4445564E` (`DEVN`) |
| Address Prefix | `zyanya:` | `zyanyatest:` | `zyanyatest:` | `zyanyadev:` |
| P2P Port (TCP) | `18111` | `18211` | `18311` | `18611` |
| gRPC Port (TCP) | `18110` | `18210` | `18210` | `18610` |
| Borsh wRPC Port | `19110` | `19210` | `19210` | `19610` |
| JSON wRPC Port | `20110` | `20210` | `20210` | `20610` |
| Target Block Rate | `1 BPS` (`1000 ms`) | `1 BPS` (`1000 ms`) | `10 BPS` (`100 ms`) | `1 BPS` (`1000 ms`) |
| GhostDAG `K` | `18` | `18` | `124` | `18` |
| `max_block_level` | `250` | `250` | `250` | `250` |
| Coinbase Maturity | `100` DAA score | `100` DAA score | `1000` DAA score | `100` DAA score |
| Premine / Dev Tax | `0%` (Zero premine) | `0%` (Zero premine) | `0%` (Zero premine) | `0%` (Zero premine) |
| DNS Seeders | `mainnet-seed.zyanya.dev` | `testnet-seed.zyanya.dev` | `testnet11-seed.zyanya.dev` | None (local) |

* **Currency Unit:** `1 ZYAN = 100_000_000 sompi` (`10^8` sompi, `SOMPI_PER_ZYANYA` in `consensus/core/src/constants.rs`).
* **DAA Window (`LEGACY_DIFFICULTY_WINDOW_SIZE`):** `2641` blocks at `1 BPS` (`sampling_activation = ForkActivation::never()` on Mainnet, Testnet-10, and Devnet).
* **Genesis Blocks (`consensus/core/src/config/genesis.rs`):**
  * **Mainnet:** hash `99f5e7f1e1f32efdba33a55a6bcd186baee9827a63c8dd173cb2721367c57815`, `bits = 536999497` (`0x2001fc49`), `nonce = 287000`, zero transaction outputs.
  * **Testnet-10:** hash `c6866e0ba3075996f0669bd7bdc26c00086d8cd345dda6f1be04f403af25cf6a`, `bits = 511699987` (`0x1e7fff13`), `nonce = 182100`, zero transaction outputs.

---

## 2. Byte-Exact Proof-of-Work Specification (`AstroBWTv3 + KHeavyHash`)

Reference implementations live in `consensus/pow/src/{lib.rs, matrix.rs, xoshiro.rs}`, `consensus/core/src/hashing/{mod.rs, header.rs}`, `crypto/hashes/src/pow_hashers.rs`, and `spectrex = "0.3.19"` (`src/astrobwtv3.rs`).

### Step 1: `pre_pow_hash` (`BLAKE2b-256`)

Compute keyed `BLAKE2b-256` (`hash_length = 32`, `key = b"BlockHash"`, `zyanya_hashes::BlockHash`) over the header bytes serialized with `timestamp = 0u64` and `nonce = 0u64`:

1. `version`: `u16` little-endian (`2` bytes).
2. `parents_by_level.len()`: `u64` little-endian (`8` bytes).
3. For each parent level in `parents_by_level`:
   * `level.len()`: `u64` little-endian (`8` bytes).
   * For each parent hash: raw `[u8; 32]` (`32` bytes).
4. `hash_merkle_root`: `[u8; 32]` (`32` bytes).
5. `accepted_id_merkle_root`: `[u8; 32]` (`32` bytes).
6. `utxo_commitment`: `[u8; 32]` (`32` bytes).
7. `timestamp`: `0u64` little-endian (`8` bytes, overridden to zero for `pre_pow_hash`).
8. `bits`: `u32` little-endian (`4` bytes).
9. `nonce`: `0u64` little-endian (`8` bytes, overridden to zero for `pre_pow_hash`).
10. `daa_score`: `u64` little-endian (`8` bytes).
11. `blue_score`: `u64` little-endian (`8` bytes).
12. `blue_work`: `write_blue_work` — convert `blue_work` (`Uint192`) to big-endian `24` bytes, strip all leading `0x00` bytes (giving `slice` of length `L`, where `L == 0` for `blue_work == 0`), write `(L as u64).to_le_bytes()` (`8` bytes) followed by `slice` (`L` bytes).
13. `pruning_point`: `[u8; 32]` (`32` bytes).

Note: `Header::hash` (`header.rs`) uses the identical byte layout and hasher, substituting the real `header.timestamp` and `header.nonce` in steps 7 and 9.

### Step 2: `pow_input_hash` (`cSHAKE256("ProofOfWorkHash")`)

Construct an 80-byte buffer and compute `cSHAKE256` (NIST SP 800-185, `output_bits = 256`, function name `N = ""`, customization string `S = b"ProofOfWorkHash"`):

```text
input[0..32]  = pre_pow_hash[0..32]
input[32..40] = header.timestamp.to_le_bytes()
input[40..72] = [0u8; 32]
input[72..80] = nonce.to_le_bytes()
pow_input_hash[0..32] = cSHAKE256(S = b"ProofOfWorkHash", N = b"", input)
```

### Step 3: `bwt_hash` (`AstroBWTv3`, `spectrex 0.3.19`)

Pass the 32-byte `pow_input_hash` into `astrobwtv3_hash`:

1. `key = SHA256(pow_input_hash)` (`32` bytes).
2. Expand `data: [u8; 256]` by encrypting `[0u8; 256]` with `Salsa20(key = key, iv = [0u8; 8])`.
3. Encrypt `data` in place using `RC4(key = data)` (`256`-byte key, keystream applied over all `256` bytes of `data`).
4. Compute initial FNV-1a 64-bit hash `lhash = FNV1a_64(data)` (offset basis `0xcbf29ce484222325`, prime `0x100000001b3`).
5. Allocate `scratch_data` (`MAX_LENGTH = 256 * 384 - 1 = 98303`, buffer size `98367` bytes). Initialize `prev_lhash = lhash`, `tries = 0u64`, and repeat:
   * `tries += 1`
   * `random_switcher = prev_lhash ^ lhash ^ tries`
   * `branch = (random_switcher & 0xff) as u8`
   * `pos1 = ((random_switcher >> 8) & 0xff) as u8`, `pos2 = ((random_switcher >> 16) & 0xff) as u8`
   * If `pos1 > pos2`, swap `pos1` and `pos2`; if `pos2 - pos1 > 32`, set `pos2 = pos1 + ((pos2 - pos1) & 0x1f)`.
   * Look up `opcode = BRANCH_TABLE[branch]` (see `spectrex-0.3.19/src/astrobwtv3.rs`). If `branch == 254 || branch == 255`, re-key `rc4 = RC4(key = data)`.
   * For `i in pos1..pos2`, transform `data[i]` across the 4 byte opcodes `(opcode >> (j*8)) & 0xff` (`j = 3, 2, 1, 0`), then apply `branch == 0 && (pos2 - pos1) % 2 == 1` bit-reversal/swap on `pos1`/`pos2`, and `branch == 253` `xxh64(seed=0, &data[..pos2])` update.
   * Let `dp_minus = data[pos1].wrapping_sub(data[pos2])`. Apply conditional mixing (`< 0x10`: `xxh64`; `< 0x20`: `fnv1a`; `< 0x30`: `SipHash-2-4(k0=tries, k1=prev_lhash)`; `<= 0x40`: `rc4.apply_keystream(&mut data)`).
   * `data[255] ^= data[pos1] ^ data[pos2]`.
   * Copy `data[0..256]` into `scratch_data[(tries - 1)*256 .. tries*256]`.
   * Break when `tries > 276 || (data[255] >= 0xf0 && tries > 260)`.
6. Compute slice length `data_len = (tries - 4) * 256 + ((((data[253] << 8) | data[254]) & 0x3ff))`. Build suffix array `sa` over `&scratch_data[..data_len]` (`suffix_array::SuffixArray` with sentinel at index `0`). Take `sa[1..data_len+1]` (each entry serialized as target-native `u32` little-endian `4` bytes on x86_64/ARM64 LE platforms) into `scratch_sa_bytes`.
7. `bwt_hash[0..32] = SHA256(scratch_sa_bytes)`.

### Step 4: HeavyHash Matrix Generation (`XoShiRo256++`)

Seed `XoShiRo256PlusPlus` with `pre_pow_hash` interpreted as four `u64` little-endian words (`[s0, s1, s2, s3]`):

* Draw `64` rows of `64` 4-bit elements (`0..15`), packing `16` nibbles per `u64` draw (`(val >> (4 * shift)) & 0x0F`, row-major).
* Check linear independence (`compute_rank() == 64`) using `f64` Gaussian elimination with pivot threshold `EPS = 1e-9` (`consensus/pow/src/matrix.rs`). If rank < 64, continue drawing from the same `XoShiRo256PlusPlus` state.

### Step 5: `heavy_hash` (`Matrix` + `cSHAKE256("HeavyHash")`)

1. Expand `bwt_hash[0..32]` into `vec[0..64]`:
   * `vec[2*i] = bwt_hash[i] >> 4`
   * `vec[2*i + 1] = bwt_hash[i] & 0x0F`
2. Compute `product[0..32]`:
   * `sum1 = sum_{j=0..63} M[2*i][j] * vec[j]`
   * `sum2 = sum_{j=0..63} M[2*i + 1][j] * vec[j]`
   * `product[i] = ((((sum1 >> 10) << 4) as u8) | ((sum2 >> 10) as u8)) ^ bwt_hash[i]`
3. `heavy_hash[0..32] = cSHAKE256(S = b"HeavyHash", N = b"", product)`.

### Step 6: Endianness & Target Comparison (Critical!)

* Convert `heavy_hash[0..32]` into an unsigned 256-bit integer as **little-endian bytes**:
  ```rust
  let pow = Uint256::from_le_bytes(heavy_hash); // byte[0] is LSB, byte[31] is MSB
  ```
* Decode `header.bits` compact target (`from_compact_target_bits` in `math/src/lib.rs`):
  * `unshifted_expt = bits >> 24`, `mant = bits & 0x00FF_FFFF`
  * If `unshifted_expt <= 3`: `target = Uint256(mant >> (8 * (3 - unshifted_expt)))`
  * Else: `target = Uint256(mant) << (8 * (unshifted_expt - 3))`
  * If `mant > 0x007F_FFFF`: `target = 0`.
* **Valid block/share condition:** `pow <= target` (numeric `Uint256` comparison).
  * **Pool Operator Endianness Trap:** Hex display of raw `Hash` prints `byte[0]..byte[31]` forward (little-endian for `Uint256`). Numeric big-endian hex (`pow.to_be_bytes()`) reverses those 32 bytes. Stratum `share_target` passed to `zyanya-miner` is **32-byte little-endian hex** (`share_target.to_le_bytes()`).
* **Genesis Short-Circuit Note:** `calc_block_level_check_pow` skips PoW checking when `header.parents_by_level.is_empty()` (genesis only). All mined blocks have non-empty `parents_by_level` and undergo full `State::check_pow`.

---

## 3. Coinbase, Maturity & Solvency Rules

Operators MUST understand Zyanya's dual-stream coinbase output structure before computing pool balances or triggering payouts.

### 3.1 Emission Schedule (`consensus/src/processes/coinbase.rs`)
* **Pre-Deflationary Subsidy:** `5_000_000_000` sompi (`50 ZYAN` per block) while `daa_score < deflationary_phase_daa_score` (`31_449_600` on Mainnet = ~1 year at 1 BPS; `604_800` on Testnet-10/Devnet = ~1 week).
* **Deflationary Phase:** Uses deterministic integer table `MAINNET_SUBSIDY_BY_MONTH_TABLE` (`727` entries, ~0.4847033515% monthly decay, `2_629_800 * bps` blocks per month) with zero floating-point math.
* **Mergeset & Red Rewards:** Each block's coinbase pays rewards for every `mergeset_blues` block inside the DAA window (to that block's coinbase script), and routes all `mergeset_reds` rewards inside the DAA window to the merging block's miner script.

### 3.2 Coinbase Maturity (`tx_validation_in_utxo_context.rs`)
* A transaction attempting to spend any coinbase UTXO is rejected with `ImmatureCoinbaseSpend` unless:
  ```text
  entry.block_daa_score + coinbase_maturity <= pov_daa_score
  ```
* `coinbase_maturity` is **`100` DAA score** on Mainnet, Testnet-10, and Devnet (`1000` on Testnet-11).

### 3.3 50% Liquid / 50% Vested Dual-Stream Payouts
For every rewarded block (`total_reward = subsidy + total_fees > 0`), `CoinbaseManager::expected_coinbase_transaction` creates **two categories of UTXOs**:

1. **50% Liquid Output (`liquid_amount = total_reward / 2`):**
   * Standard pay-to-script output matching the miner's `script_public_key`.
   * Spendable immediately once `coinbase_maturity` (`100` DAA score) passes (~100 seconds on 1 BPS).
2. **50% Vested Outputs (`vested_amount = total_reward - liquid_amount`):**
   * Split into **12 monthly CSV-locked outputs** (`OP_CHECKSEQUENCEVERIFY` prepended via `create_csv_locked_script`):
     * Months `1..=11`: `vested_amount / 12` sompi each.
     * Month `12`: `vested_amount - (monthly_amount * 11)` sompi (absorbs division remainder).
     * Relative timelock per output `i in 0..12`: `lock_blocks = (i + 1) * 2_629_800 * bps` blocks.
   * **Pool Accounting Warning:** A pool wallet's total UTXO balance includes the 50% vested CSV outputs, which **cannot be spent** until their 1-to-12-month relative block locks expire! Pool payout engines MUST credit miner **available payout balances** only from the **50% liquid** portion (or track and distribute vested tranches on their unlock schedule). Paying out 100% of nominal block rewards immediately on confirmation will drain the pool's liquid hot wallet!

---

## 4. Reference Test Vectors (`docs/astrobwtv3_vectors.json`)

Machine-readable vectors generated directly from `zyanya-pow` and `spectrex 0.3.19` are committed at [`docs/astrobwtv3_vectors.json`](astrobwtv3_vectors.json) and enforced in CI via:

```bash
cargo test -p zyanya-pow
```

Key check digests from `docs/astrobwtv3_vectors.json`:

* **Raw AstroBWTv3 (`[0x00; 32]`):** `481071260af5456a81fc11fbc0f484a777a5cadcf891af1b8422b41e2da73d19`
* **Raw AstroBWTv3 (`0001..1f`):** `11cd306416df0daa4b24080a2862141c46585dbb324ce891bb2c272729d04445`
* **Non-Genesis Header (`bits = 0x207fffff`, `nonce = 42`, `timestamp = 1770000001000`):**
  * `pre_pow_hash`: `5c390a58bb0ead6e713d8bfd8bad4166e5e62c40318d8e0696a844f2b16b4260`
  * `pow_input_hash`: `5e4d1f2a55c39ec4df28d94b9ba7697c58d379f4e5ef4e756e55559388bf49a7`
  * `astrobwtv3_hash`: `0e3d0c7b60ca1b6248f4bf245d3606f5f8a4e7d1b96463685e07e9345a9f6d23`
  * `heavy_hash` (`pow_u256_le_hex`): `5ab6d49d9be6fc6d2f3e7e3bddd1b1ab06649bd61536bac47e653c36f1d28348`
  * `pow_u256_be_hex`: `4883d2f1363c657ec4ba3615d69b6406abb1d1dd3b7e3e2f6dfce69b9dd4b65a` (`passes_target = true`)

---

## 5. Node gRPC & Stratum v1 Protocol

### 5.1 Node gRPC (`zyanyad`)
The pool bridge polls `GetBlockTemplate(pay_address, extra_data)` (or subscribes via `NotifyNewBlockTemplate`) on the daemon gRPC port (`18210` Testnet-10, `18110` Mainnet, `18610` Devnet) and submits blocks meeting `pow <= block_target` via `SubmitBlock(block, allow_non_daa_blocks = false)`.

### 5.2 Stratum v1 Wire Schema (`zyanya-miner --pool`)
`zyanya-miner` (`src/stratum_client.rs`) speaks newline-delimited JSON-RPC over TCP:

1. **`mining.subscribe` (miner -> pool):**
   ```json
   {"id":1,"method":"mining.subscribe","params":["zyanya-miner/0.3.18"]}
   ```
   Pool replies:
   ```json
   {"id":1,"result":[["mining.notify","zyanya-1"],"",0],"error":null}
   ```
2. **`mining.authorize` (miner -> pool):**
   ```json
   {"id":2,"method":"mining.authorize","params":["<MINING_ADDRESS_OR_WORKER>","x"]}
   ```
   Pool replies `{"id":2,"result":true,"error":null}` and pushes the current job immediately.
3. **`mining.notify` (pool -> miner):**
   `params = [job_id, wire_block, share_target_hex_le, clean_jobs]`
   * `wire_block` uses **snake_case** field names matching `protowire::RpcBlock`: `header` (`version`, `parents: [{parent_hashes: [...]}]`, `hash_merkle_root`, `accepted_id_merkle_root`, `utxo_commitment`, `timestamp`, `bits`, `nonce`, `daa_score`, `blue_work` hex via `ToRpcHex`, `pruning_point`, `blue_score`), `transactions: []`, `verbose_data: null`.
   * `share_target_hex_le`: 64-char lowercase hex encoding of the 32-byte little-endian `Uint256` share target.
4. **`mining.submit` (miner -> pool):**
   ```json
   {"id":101,"method":"mining.submit","params":["<WORKER>","<JOB_ID>","<NONCE_HEX_NO_0X>"]}
   ```
   Pool parses `u64::from_str_radix(nonce_hex, 16)`, rejects unknown jobs (`21`), duplicates (`22`), or shares with `pow > share_target` (`23`), and submits blocks when `pow <= block_target`.

---

## 6. Running `zyanya-stratum-bridge`

### Build From Workspace
```bash
cargo build --release -p zyanya-stratum-bridge
```

### Run on Testnet-10
```bash
# 1. Start node
./zyanyad --testnet --utxoindex --rpclisten 127.0.0.1:18210

# 2. Start Stratum bridge (16x easier pool shares)
./zyanya-stratum-bridge \
  --listen [::]:3334 \
  --rpcserver 127.0.0.1:18210 \
  --mining-address <YOUR_ZYANYATEST_ADDRESS> \
  --share-target-multiplier 16

# 3. Point miner(s) at the bridge
./zyanya-miner --testnet --pool [::1]:3334 --mining-address <WORKER_NAME> --threads 8
```

### Docker Compose Deployment
```bash
cp deploy/stratum-bridge/stratum-bridge.env.example deploy/stratum-bridge/.env
# Edit deploy/stratum-bridge/.env and set ZYANYA_MINING_ADDRESS
docker compose -f deploy/stratum-bridge/docker-compose.yml up -d --build
```

### Linux `systemd` Deployment
```bash
sudo install -m 0755 target/release/zyanya-stratum-bridge /usr/local/bin/zyanya-stratum-bridge
sudo mkdir -p /etc/zyanya
sudo cp deploy/stratum-bridge/stratum-bridge.env.example /etc/zyanya/stratum-bridge.env
# Edit /etc/zyanya/stratum-bridge.env and set ZYANYA_MINING_ADDRESS
sudo cp deploy/stratum-bridge/zyanya-stratum-bridge.service /etc/systemd/system/zyanya-stratum-bridge.service
sudo systemctl daemon-reload
sudo systemctl enable --now zyanya-stratum-bridge
```
