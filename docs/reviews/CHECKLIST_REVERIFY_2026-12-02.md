# Mainnet Launch Checklist Re-Verification (2026-12-02)

- Target: `docs/MAINNET_LAUNCH_CHECKLIST.md` (Tracks 1-10, all marked READY).
- Audited commit: `0a32d0c` on `main`. The audit was static: no builds, no network calls.
- Status keys: **VERIFIED** = code or doc proves the claim. **STALE** = the claim is marked done, but code disagrees. **OPEN** = no evidence in the repo.
- Citations are `path:line` at `0a32d0c`.

## 1. Summary per track

| Track | Area | Verified | Stale | Open | Checklist says |
| :--- | :--- | :---: | :---: | :---: | :--- |
| 1 | Consensus & core params | 7 | 2 | 0 | READY |
| 2 | Security & determinism audits | 8 | 1 | 0 | READY |
| 3 | Subnetwork 3 DEX & contracts | 2 | 2 | 2 | READY |
| 4 | WebMCP & agent faucet | 5 | 3 | 0 | READY |
| 5 | P2P mesh & seed nodes | 3 | 2 | 2 | READY |
| 6 | Mining & AstroBWTv3 | 4 | 1 | 2 | READY |
| 7 | Release packaging & binaries | 1 | 3 | 2 | READY |
| 8 | Stealth launch | 3 | 0 | 4 | READY |
| 9 | Session keys & MCP gateway | 9 | 0 | 2 | READY |
| 10 | IPv6 anti-eclipse | 8 | 0 | 0 | READY |
| **Total** | | **50** | **14** | **14** | |

Verdict: **NO-GO.** Track 10 and Track 9 are sound. Tracks 1, 5 and 7 hold launch blockers. The Oct 1, 2026 target date has passed with no mainnet.

## 2. Per-item results

### Track 1: Consensus & core parameters

| Item | Status | Evidence |
| :--- | :--- | :--- |
| Zero-premine genesis (0 outputs, OP_FALSE, `ZYAN-MAINNET`) | VERIFIED | `consensus/core/src/config/genesis.rs:83-91`, test `consensus/core/src/config/params.rs:675-679` |
| Magic `ZYAN` and mainnet ports 18111/18110/19110/20110 | VERIFIED | `params.rs:397`, test `params.rs:660-667`, `consensus/core/src/network.rs:44-65,244` |
| Isolation from testnet 18210/18211 and devnet 18610 | VERIFIED | `network.rs:45-47,245-246`, testnet magic `ZYNT` `params.rs:463` |
| `MAINNET_SUBSIDY_BY_MONTH_TABLE` (727 steps, integer) | VERIFIED | `consensus/src/processes/coinbase.rs:321`, selection `coinbase.rs:93-94` |
| Supply ceiling ~28.7B | VERIFIED | test bounds 27.5B-28.7B `coinbase.rs:544-548` |
| Dual-stream vesting (50% liquid, 50% over 12 months) | VERIFIED | `coinbase.rs:134-153`. Note: implemented as 12 CSV-locked outputs, not a "covenant". Each coinbase holds 13 outputs. |
| Address prefixes `zyanya:` / `zyanyatest:` | VERIFIED | `crypto/addresses/src/lib.rs:86-87,117-118` |
| Launch-safe `max_block_level` (implied by "READY") | **STALE** | Mainnet `max_block_level: 225` at `params.rs:392`. Testnet moved 225 -> 250 in `830b219` because CPU-difficulty hashes (~248 bits) put every block on level 0 and the pruning proof grew to the full history (`params.rs:456-458`). Mainnet genesis bits `0x2001f649` are the same CPU-difficulty class. No test asserts the mainnet value. |
| "Verified by `verify_preflight_config.py` (51/51)" | **STALE** | The script checks for the string `testnet-dnsseed-1.zyanya-network.org` (`scripts/verify_preflight_config.py:457`), which `0a32d0c` removed from `params.rs`. The script checks only string presence, not DNS resolution, and never checks `max_block_level`. |

### Track 2: Security & determinism audits

| Item | Status | Evidence |
| :--- | :--- | :--- |
| CRIT-01 SStore stack order | VERIFIED | Recorded false positive, `AUDIT.md:37` |
| HIGH-01 `HashMap` -> `BTreeMap` in state storage | **STALE** | Consensus `ContractStateCache` still uses `HashMap` (`consensus/src/model/stores/contract.rs:1,67-69`). `git log -S BTreeMap` on that file is empty. Only the VM-local `zyanya-vm/src/state.rs:21-22` uses `BTreeMap`. Impact is low today: `commit_cache_batch` writes distinct keys to a RocksDB batch (`contract.rs:165-187`), so order does not change the result. The audit text is still false. |
| HIGH-02 checked VM arithmetic | VERIFIED | `zyanya-vm/src/vm.rs:114,121,128,160` |
| MED-01 dynamic gas on `Pow` | VERIFIED | `vm.rs:157-158` |
| MED-02 fixed-point money math | VERIFIED | `AUDIT.md:170`. Note: AUDIT MED-02 is wallet decimal parsing, not "Subnetwork 3" math as the checklist says. ZCL contracts are integer-only. |
| HIGH-03 `--show-secret` gate | VERIFIED | `zyanya-wallet/src/main.rs:106,141,157,234` |
| HIGH-04 pagination and rate limiting | VERIFIED | `zyanya-explorer/src/api.rs:194,287,299` (`.min(100)`), per-IP limiter `zyanya-explorer/src/main.rs:25-48,259` |
| MED-04 write endpoints off by default | VERIFIED | `api.rs:326` (default false) |
| LOW-01 0600 key files | VERIFIED | `zyanya-wallet/src/key_management.rs:126`, `wallet/core/src/storage/local/wallet.rs:76` |

### Track 3: Subnetwork 3 DEX & contracts

| Item | Status | Evidence |
| :--- | :--- | :--- |
| `dex.zcl` constant-product AMM, 0.3% fee | VERIFIED | `dex.zcl:2,53,69-72` |
| `bonding_curve.zcl` price curve | VERIFIED | `bonding_curve.zcl:78-89` |
| `staking.zcl` gets 0.3% swap fee | **STALE** | `dex.zcl` and `router.zcl` never call staking. `depositRewards` (`staking.zcl:57-64`) has no caller check and moves no value, so any caller can inflate `totalRewards`. |
| Auto-migration to AMM at 10 ZYAN reserve | **STALE** | `bonding_curve.zcl:84-86` only sets `is_graduated` flag key 3. No code creates or seeds an AMM pool. |
| 0% founder access / permanent liquidity lock | OPEN | `init` owner is placeholder "holder key 1" (`bonding_curve.zcl:14`: "In production this would be the deployer's address"). No lock code found. |
| 1.65M-swap stress test, 8.0 TPS | OPEN | No log, script or report in the repo. The only hit is the checklist itself. |

Side note: the public explorer serves hard-coded token rows with `graduated_to_dex: true` (`zyanya-explorer/src/client.rs:2317-2370`).

### Track 4: WebMCP & agent faucet

| Item | Status | Evidence |
| :--- | :--- | :--- |
| `docs/ai/mcp.json` with tool schemas | VERIFIED | `docs/ai/mcp.json:14-150` |
| `llms.txt`, `llms-full.txt` | VERIFIED | `docs/ai/` holds both files |
| Tools `zyanya_claim_genesis_spark`, `zyanya_get_pioneer_node_status` registered | VERIFIED | `zyanya-explorer/src/api.rs:923,950`, test `api.rs:1194` |
| Genesis Spark reward 2.0 + 8.0 ZYAN | **STALE** | `api.rs:938-948` returns fixed JSON `"claimed": true, "total_spark_zyan": 10.0`. It makes no transfer. Zero premine leaves no fund source. The tool tells agents they were paid. `zyanya_get_pioneer_node_status` returns fixed values (`api.rs:955-964`). |
| Sybil defenses (node-ID binding, nonce, 72 h cooldown) | **STALE** | No state, nonce or cooldown in the handler (`api.rs:923-949`). The "/64 subnet verified" text is a literal string. |
| `install.ps1` Windows bootstrap and key generation | VERIFIED | `install.ps1:150-156,256` |
| `install.sh` Linux bootstrap and systemd | VERIFIED | `install.sh:164,243-266` |
| Completion cards with WebMCP prompts | **STALE** | Neither installer contains `mcp`. Note: both default to mainnet but list only the testnet Chicago seed (`install.sh:18-26`). |

### Track 5: P2P mesh & seed nodes

| Item | Status | Evidence |
| :--- | :--- | :--- |
| US East seed (`10.10.1.250`, `2606:8ac0:...`) | **STALE** | `10.10.1.250` is RFC 1918 (homelab LXC). `docs/NETWORK.md:52` says "mainnet seeds: announced at launch". No mainnet seed address is in code or installers. |
| London seed (Vultr) | OPEN | `NETWORK.md:54-56` names a region only. No address. |
| Tokyo seed (Vultr) | OPEN | `NETWORK.md:57-59` names a region only. No address. |
| DNS seeders in `params.rs` | **STALE** | Mainnet still lists `mainnet-dnsseed-{1,2}.zyanya-network.org` and `-3.zyanya-network.xyz` (`params.rs:339-342`). The testnet block in the same file says "The zyanya-network.org/.xyz names were never registered" (`params.rs:404`). `NETWORK.md:38-41` still lists the removed testnet names. |
| Port matrix | VERIFIED | `network.rs:44-65,244-246` |
| `ufw` / `netsh` rules documented | VERIFIED | `docs/NETWORK.md:87-98` |
| Filter IPv4-mapped, bogon, link-local | VERIFIED | `utils/src/networking.rs:123-153`, `protocol/p2p/src/core/connection_handler.rs:358-366` |

### Track 6: Mining & AstroBWTv3

| Item | Status | Evidence |
| :--- | :--- | :--- |
| Standalone `zyanya-miner` with `--threads/--cpu-percent/--dynamic` | VERIFIED | The miner is a separate repo `../zyanya-miner` (HEAD `6e5d048`, version 0.3.18), `src/cli.rs:46-49`. It is not in this workspace (`scripts/package_release.py:26`). |
| Scaling test on Ryzen 7 8700G | OPEN | No result artifact |
| Genesis bits `536999497` (`0x2001fc49`) | **STALE** (doc) | Value is correct at `genesis.rs:79`. The hex is `0x2001f649`, not `0x2001fc49`. |
| DAA window calibrated, no deadlocks | OPEN | Claim only. `docs/reviews/SECTION_5_POW_MINING.md:8` says GO, but no test proves the claim. |
| `docs/MINING_QUICKSTART.md` | VERIFIED | `MINING_QUICKSTART.md:118-133` |
| `zyanya-miner.service` unit | VERIFIED | Inline in `MINING_QUICKSTART.md:148`. No unit file ships. |
| Dual-stream payout documented | VERIFIED | `MINING_QUICKSTART.md:46` |

### Track 7: Release packaging & binaries

| Item | Status | Evidence |
| :--- | :--- | :--- |
| Windows x64 build of 5 binaries as v1.0.0-mainnet | **STALE** | Workspace version is `0.3.17` (`Cargo.toml:71`). No `v1.0.0-mainnet` tag exists. Tags are `v0.3.17-testnet`, `v0.4.0`, `v1.0.0-agent-native`, `v1.0.1`. |
| `scripts/package_release.py` | **STALE** | The script builds nothing. `find_binary` takes the first prebuilt binary from `../zyanya-v0.4.0-*` or `/opt/zyanya/zyanya-testnet/bin` (`package_release.py:94-101`). It labels the result `--version` default `v1.0.0` (`:203`). |
| `zyanya-v1.0.0-mainnet-windows-x64.zip` (32.96 MB) | OPEN | No artifact. `release/` and `dist/` are gitignored. |
| SHA256 `adbc9c41...` | **STALE** | The hash predates `fe07cb7` (WebMCP fixes), `830b219` and any `max_block_level` fix. A rebuild must change it. `docs/RELEASE_NOTES_v1.0.0.md:34` repeats it. |
| Release notes drafted | VERIFIED | `docs/RELEASE_NOTES_v1.0.0.md` |
| Reproducible builds (not in checklist, required for verifiable hashes) | OPEN | `Cargo.lock` is gitignored (`.gitignore:4`, `git ls-files Cargo.lock` is empty). `/rust-toolchain` is gitignored. CI uses `dtolnay/rust-toolchain@stable` and no `--locked` on builds (`.github/workflows/ci.yaml:18,115`). |

### Track 8: Stealth launch

| Item | Status | Evidence |
| :--- | :--- | :--- |
| Zero social media policy | VERIFIED | `docs/COMMUNITY_LAUNCH_KIT.md:88` |
| Cypherpunk notice in launch kit | VERIFIED | `COMMUNITY_LAUNCH_KIT.md:1,11` |
| GitHub release tag `v1.0.0-mainnet` | OPEN | No tag (see Track 7) |
| SourceForge mirror | OPEN | `scripts/publish_sourceforge_release.py` exists. No proof of a publish. |
| Explorer live at `zyanya.scottcloudhawk.org` | OPEN | Not re-checked (no network). The docs show it serves `testnet-10` (`AGENTS.md` sample). |
| Read-only default | VERIFIED | `zyanya-explorer/src/api.rs:326` |
| Launch-day sequence (Oct 1, 00:00 UTC) | OPEN | The date passed (`COMMUNITY_LAUNCH_KIT.md:5`). No mainnet seeds exist to start block production. |

### Track 9: Session keys & WebMCP gateway

| Item | Status | Evidence |
| :--- | :--- | :--- |
| `SessionPolicy` | VERIFIED | `wallet/core/src/session.rs:37` |
| `SessionCertificate` | VERIFIED | `session.rs:144` |
| `ScopedSessionKey` | VERIFIED | `session.rs:243` |
| Unit tests (claimed 7) | VERIFIED | 8 `#[test]` in `session.rs` |
| CLI `session create/verify/check` | VERIFIED | `cli/src/modules/session.rs:24-30` |
| `/mcp.json` manifest, protocol `2024-11-05` | VERIFIED | `zyanya-explorer/src/api.rs:1120` |
| `/mcp/rpc` dispatch (initialize, ping, tools/list, tools/call) | VERIFIED | `api.rs:1116-1148`, test `api.rs:1199-1216` |
| Fail-closed `-32003`, certificate required | VERIFIED | `api.rs:991-1054`, no-cert branch rejects at `api.rs:1098-1099` (SECTION_6 auth bypass fixed) |
| Schnorr certificate verification | VERIFIED | `api.rs:989-995` |
| 18-vector prompt-injection suite | OPEN | No test or report found |
| 65+ req/s, sub-150 ms | OPEN | No benchmark artifact. The explorer per-IP limiter is 100 req/s (`main.rs:25`). |

Note: the daily velocity map is in memory (`api.rs:1003-1011`, `client.session_velocities`). An explorer restart resets each session's daily spend to 0.

### Track 10: IPv6 anti-eclipse

| Item | Status | Evidence |
| :--- | :--- | :--- |
| `/64` cap = 1 | VERIFIED | `protocol/p2p/src/core/connection_handler.rs:36,71-75` |
| `/48` cap = 4 | VERIFIED | `connection_handler.rs:38,77-81` |
| Reject before buffer allocation with `resource_exhausted` | VERIFIED | Prefix check `:372-376` runs before channel build `:403-405` |
| RAII `PrefixSlotGuard` | VERIFIED | `connection_handler.rs:319-336,377-380` |
| Prefix-concentration eviction | VERIFIED | `components/connectionmanager/src/lib.rs:264-298` |
| Evict most over-represented `/48` first | VERIFIED | `connectionmanager/src/lib.rs:274-288` |
| `ipv6_to_netgroup_64/48` helpers | VERIFIED | `components/addressmanager/src/lib.rs:28,36`, tests `:866-876` |
| `/64` + `/48` outbound de-weighting | VERIFIED | `addressmanager/src/lib.rs:517-527` |

## 3. Ranked launch blockers

1. **Mainnet `max_block_level: 225`** (`params.rs:392`). This is the value that broke testnet sync (fixed for testnet in `830b219`, `params.rs:456-458`). Changing it after genesis is a hard fork. No test pins the mainnet value.
2. **Mainnet DNS seeders are unregistered domains** (`params.rs:339-342`). The same file says the names "were never registered" (`params.rs:404`).
3. **No mainnet seed nodes exist.** `NETWORK.md:52` defers them. US East is private `10.10.1.250`. The installers list only the testnet Chicago seed (`install.sh:19`).
4. **Release builds cannot be reproduced.** `Cargo.lock` and `/rust-toolchain` are gitignored (`.gitignore:4`). CI builds use floating `@stable` without `--locked`.
5. **The packager ships stale prebuilt binaries.** `package_release.py:94-101` prefers `zyanya-v0.4.0-*` and `/opt/.../zyanya-testnet/bin`. The published SHA `adbc9c41...` predates `fe07cb7` and `830b219`.
6. **Version identity is wrong.** Binaries report `0.3.17` (`Cargo.toml:71`), but the artifacts say `v1.0.0-mainnet`. No such tag exists. `v1.0.0-agent-native` and `v1.0.1` tags already exist.
7. **Genesis Spark is a stub** (`api.rs:938-948`). It returns `claimed: true, 10 ZYAN` with no transfer and no Sybil state. Zero premine gives it no fund source.
8. **Staking reward is open to forgery.** `depositRewards` (`staking.zcl:57-64`) has no auth and moves no value. `dex.zcl` never routes fees to staking.
9. **Bonding-curve graduation is a flag only** (`bonding_curve.zcl:84-86`). There is no AMM migration. The `init` owner is the placeholder "holder key 1" (`bonding_curve.zcl:14`).
10. **The preflight gate is stale and incomplete.** `verify_preflight_config.py:452-458` checks unregistered or removed seed strings and never checks `max_block_level`. The "51/51" status cannot be trusted.

Other stale items (non-blocking): AUDIT HIGH-01 `BTreeMap` claim is false (`contract.rs:67-69`). The in-memory session velocity resets on restart (`api.rs:1003-1011`). The genesis bits hex typo is in Track 6. The `NETWORK.md:38-41` testnet seeders are stale.
