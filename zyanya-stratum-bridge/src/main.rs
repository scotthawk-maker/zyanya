use clap::Parser;
use log::{info, warn, Level, LevelFilter, Metadata, Record};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::{HashSet, VecDeque},
    net::SocketAddr,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::{broadcast, RwLock},
};
use zyanya_addresses::Address;
use zyanya_consensus_core::header::Header;
use zyanya_grpc_client::GrpcClient;
use zyanya_math::Uint256;
use zyanya_pow::State as PowState;
use zyanya_rpc_core::{
    api::rpc::RpcApi,
    model::{block::RpcRawBlock, header::RpcRawHeader},
    ToRpcHex,
};

const MAX_ACTIVE_JOBS: usize = 32;
const MAX_LINE_BYTES: usize = 65_536;

struct StderrLogger;

impl log::Log for StderrLogger {
    fn enabled(&self, metadata: &Metadata) -> bool {
        metadata.level() <= log::max_level()
    }

    fn log(&self, record: &Record) {
        if self.enabled(record.metadata()) {
            let secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
            eprintln!("{} [{:>5}] {}: {}", secs, record.level(), record.target(), record.args());
        }
    }

    fn flush(&self) {}
}

static LOGGER: StderrLogger = StderrLogger;

fn init_logger(debug: bool) {
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(if debug { LevelFilter::Debug } else { LevelFilter::Info });
    let _ = Level::Info;
}

#[derive(Debug, Parser)]
#[command(name = "zyanya-stratum-bridge", version, about = "Zyanya gRPC-to-Stratum-v1 bridge for AstroBWTv3 CPU miners")]
struct Cli {
    /// TCP listen address for Stratum miners (e.g. 0.0.0.0:3334 or [::]:3334)
    #[arg(long, default_value = "0.0.0.0:3334")]
    listen: String,

    /// zyanyad gRPC endpoint (host:port or grpc://host:port)
    #[arg(long, default_value = "127.0.0.1:18210")]
    rpcserver: String,

    /// Pool/miner payout address (e.g. zyanyatest:... or zyanyadev:...)
    #[arg(long)]
    mining_address: String,

    /// Fixed 32-byte little-endian share target hex (64 hex chars). Overrides --share-target-multiplier.
    #[arg(long)]
    share_target: Option<String>,

    /// Multiply template block target by N (saturating at Uint256::MAX) for easier pool shares
    #[arg(long, default_value_t = 1)]
    share_target_multiplier: u64,

    /// Block template poll interval in milliseconds
    #[arg(long, default_value_t = 500)]
    poll_interval_ms: u64,

    /// Coinbase extra_data string passed in GetBlockTemplate
    #[arg(long, default_value = "zyanya-stratum-bridge")]
    extra_data: String,

    /// Broadcast templates even when zyanyad reports is_synced=false (for devnet/bootstrapping)
    #[arg(long)]
    allow_not_synced: bool,

    /// Enable debug logging
    #[arg(long)]
    debug: bool,
}

/// Wire JSON representation matching `zyanya-miner/src/stratum_client.rs` (`protowire::RpcBlock` serde format).
#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
struct WireRpcBlock {
    header: Option<WireRpcBlockHeader>,
    transactions: Vec<Value>,
    verbose_data: Option<Value>,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
struct WireRpcBlockHeader {
    version: u32,
    parents: Vec<WireRpcBlockLevelParents>,
    hash_merkle_root: String,
    accepted_id_merkle_root: String,
    utxo_commitment: String,
    timestamp: i64,
    bits: u32,
    nonce: u64,
    daa_score: u64,
    blue_work: String,
    pruning_point: String,
    blue_score: u64,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
struct WireRpcBlockLevelParents {
    parent_hashes: Vec<String>,
}

impl WireRpcBlock {
    fn from_raw_header(h: &RpcRawHeader) -> Self {
        Self {
            header: Some(WireRpcBlockHeader {
                version: h.version.into(),
                parents: h
                    .parents_by_level
                    .iter()
                    .map(|lvl| WireRpcBlockLevelParents {
                        parent_hashes: lvl.iter().map(|hash| hash.to_string()).collect(),
                    })
                    .collect(),
                hash_merkle_root: h.hash_merkle_root.to_string(),
                accepted_id_merkle_root: h.accepted_id_merkle_root.to_string(),
                utxo_commitment: h.utxo_commitment.to_string(),
                timestamp: h.timestamp.try_into().unwrap_or(i64::MAX),
                bits: h.bits,
                nonce: h.nonce,
                daa_score: h.daa_score,
                blue_work: h.blue_work.to_rpc_hex(),
                pruning_point: h.pruning_point.to_string(),
                blue_score: h.blue_score,
            }),
            transactions: Vec::new(),
            verbose_data: None,
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct TemplateFingerprint {
    hash_merkle_root: zyanya_hashes::Hash,
    parents_by_level: Vec<Vec<zyanya_hashes::Hash>>,
    bits: u32,
    daa_score: u64,
}

impl TemplateFingerprint {
    fn from_header(h: &RpcRawHeader) -> Self {
        Self {
            hash_merkle_root: h.hash_merkle_root,
            parents_by_level: h.parents_by_level.clone(),
            bits: h.bits,
            daa_score: h.daa_score,
        }
    }
}

struct StratumJob {
    id: String,
    fingerprint: TemplateFingerprint,
    raw_block: RpcRawBlock,
    wire_block: WireRpcBlock,
    pow_state: Arc<PowState>,
    block_target: Uint256,
    share_target: Uint256,
    share_target_hex_le: String,
    seen_nonces: HashSet<u64>,
}

impl StratumJob {
    fn from_raw_block(id: String, raw_block: RpcRawBlock, fixed_share_target: Option<Uint256>, multiplier: u64) -> Self {
        let header: Header = (&raw_block.header).into();
        let pow_state = Arc::new(PowState::new(&header));
        let block_target = Uint256::from_compact_target_bits(raw_block.header.bits);
        let share_target = match fixed_share_target {
            Some(t) => t,
            None => compute_share_target(block_target, multiplier),
        };
        let share_target_hex_le = hex::encode(share_target.to_le_bytes());
        let wire_block = WireRpcBlock::from_raw_header(&raw_block.header);
        let fingerprint = TemplateFingerprint::from_header(&raw_block.header);
        Self {
            id,
            fingerprint,
            raw_block,
            wire_block,
            pow_state,
            block_target,
            share_target,
            share_target_hex_le,
            seen_nonces: HashSet::new(),
        }
    }

    fn notify_line(&self) -> String {
        let msg = json!({
            "id": Value::Null,
            "method": "mining.notify",
            "params": [&self.id, &self.wire_block, &self.share_target_hex_le, true]
        });
        format!("{}\n", msg)
    }
}

fn compute_share_target(block_target: Uint256, multiplier: u64) -> Uint256 {
    let m = multiplier.max(1);
    if m == 1 {
        return block_target;
    }
    let (scaled, overflow) = block_target.overflowing_mul_u64(m);
    if overflow {
        Uint256::MAX
    } else {
        scaled
    }
}

fn parse_share_target_hex(s: &str) -> Result<Uint256, String> {
    let raw = s.trim().strip_prefix("0x").unwrap_or(s.trim());
    let bytes = hex::decode(raw).map_err(|e| format!("invalid hex share target: {}", e))?;
    if bytes.len() != 32 {
        return Err(format!("share target must be 32 bytes (64 hex chars), got {}", bytes.len()));
    }
    let mut le = [0u8; 32];
    le.copy_from_slice(&bytes);
    Ok(Uint256::from_le_bytes(le))
}

fn normalize_grpc_url(addr: &str) -> String {
    let trimmed = addr.trim();
    if trimmed.starts_with("grpc://") || trimmed.starts_with("http://") || trimmed.starts_with("https://") {
        trimmed.to_string()
    } else {
        format!("grpc://{}", trimmed)
    }
}

#[async_trait::async_trait]
trait BlockSubmitter: Send + Sync {
    async fn submit_block(&self, block: RpcRawBlock) -> Result<(), String>;
}

struct GrpcSubmitter {
    client: RwLock<Option<GrpcClient>>,
}

#[async_trait::async_trait]
impl BlockSubmitter for GrpcSubmitter {
    async fn submit_block(&self, block: RpcRawBlock) -> Result<(), String> {
        let client = self
            .client
            .read()
            .await
            .clone()
            .ok_or_else(|| "no active gRPC client".to_string())?;
        let resp = client.submit_block(block, false).await.map_err(|e| e.to_string())?;
        if resp.report.is_success() {
            Ok(())
        } else {
            Err(format!("{:?}", resp.report))
        }
    }
}

struct BridgeState {
    jobs: RwLock<VecDeque<StratumJob>>,
    notify_tx: broadcast::Sender<String>,
    submitter: Arc<dyn BlockSubmitter>,
    next_job_seq: AtomicU64,
    next_session_seq: AtomicU64,
    shares_accepted: AtomicU64,
    shares_rejected: AtomicU64,
    blocks_submitted: AtomicU64,
}

impl BridgeState {
    fn new(submitter: Arc<dyn BlockSubmitter>) -> Self {
        let (notify_tx, _) = broadcast::channel(64);
        Self {
            jobs: RwLock::new(VecDeque::with_capacity(MAX_ACTIVE_JOBS)),
            notify_tx,
            submitter,
            next_job_seq: AtomicU64::new(1),
            next_session_seq: AtomicU64::new(1),
            shares_accepted: AtomicU64::new(0),
            shares_rejected: AtomicU64::new(0),
            blocks_submitted: AtomicU64::new(0),
        }
    }

    async fn push_template(
        &self,
        raw_block: RpcRawBlock,
        fixed_share_target: Option<Uint256>,
        multiplier: u64,
    ) -> Option<String> {
        let fp = TemplateFingerprint::from_header(&raw_block.header);
        {
            let jobs = self.jobs.read().await;
            if let Some(latest) = jobs.back() {
                if latest.fingerprint == fp {
                    return None;
                }
            }
        }
        let seq = self.next_job_seq.fetch_add(1, Ordering::Relaxed);
        let job_id = format!("{:x}", seq);
        let daa = raw_block.header.daa_score;
        let bits = raw_block.header.bits;
        let job = StratumJob::from_raw_block(job_id.clone(), raw_block, fixed_share_target, multiplier);
        let notify = job.notify_line();
        {
            let mut jobs = self.jobs.write().await;
            if jobs.len() >= MAX_ACTIVE_JOBS {
                jobs.pop_front();
            }
            jobs.push_back(job);
        }
        let _ = self.notify_tx.send(notify);
        info!("Broadcast new job_id={} daa_score={} bits={:#010x}", job_id, daa, bits);
        Some(job_id)
    }

    async fn latest_notify(&self) -> Option<String> {
        self.jobs.read().await.back().map(|j| j.notify_line())
    }

    async fn handle_submit(&self, worker: &str, job_id: &str, nonce_hex: &str) -> Result<(), (i64, &'static str)> {
        let clean = nonce_hex.trim().strip_prefix("0x").or_else(|| nonce_hex.trim().strip_prefix("0X")).unwrap_or(nonce_hex.trim());
        let nonce = u64::from_str_radix(clean, 16).map_err(|_| (20, "Malformed nonce hex"))?;

        let (pow_state, share_target, block_target, raw_block) = {
            let jobs = self.jobs.read().await;
            let Some(job) = jobs.iter().find(|j| j.id == job_id) else {
                self.shares_rejected.fetch_add(1, Ordering::Relaxed);
                return Err((21, "Job not found or stale"));
            };
            if job.seen_nonces.contains(&nonce) {
                self.shares_rejected.fetch_add(1, Ordering::Relaxed);
                return Err((22, "Duplicate share"));
            }
            (
                Arc::clone(&job.pow_state),
                job.share_target,
                job.block_target,
                job.raw_block.clone(),
            )
        };

        let pow = tokio::task::spawn_blocking(move || pow_state.calculate_pow(nonce))
            .await
            .map_err(|_| (20, "Internal PoW verification failure"))?;

        if pow > share_target {
            self.shares_rejected.fetch_add(1, Ordering::Relaxed);
            return Err((23, "Share above target"));
        }

        {
            let mut jobs = self.jobs.write().await;
            let Some(job) = jobs.iter_mut().find(|j| j.id == job_id) else {
                self.shares_rejected.fetch_add(1, Ordering::Relaxed);
                return Err((21, "Job not found or stale"));
            };
            if !job.seen_nonces.insert(nonce) {
                self.shares_rejected.fetch_add(1, Ordering::Relaxed);
                return Err((22, "Duplicate share"));
            }
        }

        let total_accepted = self.shares_accepted.fetch_add(1, Ordering::Relaxed) + 1;
        info!("Accepted share worker={} job_id={} nonce={:x} total_accepted={}", worker, job_id, nonce, total_accepted);

        if pow <= block_target {
            let mut solved = raw_block;
            solved.header.nonce = nonce;
            match self.submitter.submit_block(solved).await {
                Ok(()) => {
                    let count = self.blocks_submitted.fetch_add(1, Ordering::Relaxed) + 1;
                    info!("BLOCK ACCEPTED by zyanyad! worker={} job_id={} nonce={:x} total_blocks={}", worker, job_id, nonce, count);
                }
                Err(e) => {
                    warn!("Block submission failed worker={} job_id={} nonce={:x}: {}", worker, job_id, nonce, e);
                }
            }
        }

        Ok(())
    }
}

fn stratum_ok(id: Option<&Value>, result: Value) -> String {
    format!("{}\n", json!({ "id": id.cloned().unwrap_or(Value::Null), "result": result, "error": Value::Null }))
}

fn stratum_err(id: Option<&Value>, code: i64, msg: &str) -> String {
    format!("{}\n", json!({ "id": id.cloned().unwrap_or(Value::Null), "result": Value::Null, "error": [code, msg, Value::Null] }))
}

async fn handle_miner_connection(stream: TcpStream, peer: SocketAddr, state: Arc<BridgeState>) {
    let sid = state.next_session_seq.fetch_add(1, Ordering::Relaxed);
    info!("Miner connected: {} (session={})", peer, sid);
    let (reader, mut writer) = stream.into_split();
    let mut lines = BufReader::new(reader).lines();
    let mut notify_rx = state.notify_tx.subscribe();
    let mut authorized_worker: Option<String> = None;

    loop {
        tokio::select! {
            line_res = lines.next_line() => {
                match line_res {
                    Ok(Some(line)) => {
                        if line.len() > MAX_LINE_BYTES {
                            warn!("Closing oversized Stratum line from {}", peer);
                            break;
                        }
                        if line.trim().is_empty() {
                            continue;
                        }
                        let req: Value = match serde_json::from_str(&line) {
                            Ok(v) => v,
                            Err(_) => {
                                let _ = writer.write_all(stratum_err(None, 20, "Malformed JSON").as_bytes()).await;
                                continue;
                            }
                        };
                        let id = req.get("id");
                        let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
                        let params = req.get("params").and_then(|p| p.as_array());

                        match method {
                            "mining.subscribe" => {
                                let resp = stratum_ok(id, json!([["mining.notify", format!("zyanya-{}", sid)], "", 0]));
                                if writer.write_all(resp.as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                            "mining.authorize" => {
                                let worker = params
                                    .and_then(|p| p.first())
                                    .and_then(|v| v.as_str())
                                    .map(str::trim)
                                    .filter(|s| !s.is_empty())
                                    .map(str::to_string);
                                let Some(worker_name) = worker else {
                                    let _ = writer.write_all(stratum_err(id, 24, "Unauthorized: missing worker").as_bytes()).await;
                                    continue;
                                };
                                authorized_worker = Some(worker_name.clone());
                                if writer.write_all(stratum_ok(id, Value::Bool(true)).as_bytes()).await.is_err() {
                                    break;
                                }
                                if let Some(notify) = state.latest_notify().await {
                                    if writer.write_all(notify.as_bytes()).await.is_err() {
                                        break;
                                    }
                                }
                            }
                            "mining.submit" => {
                                let fallback_worker = authorized_worker.as_deref().unwrap_or("");
                                let Some(arr) = params else {
                                    let _ = writer.write_all(stratum_err(id, 20, "Invalid params").as_bytes()).await;
                                    continue;
                                };
                                if arr.len() < 3 {
                                    let _ = writer.write_all(stratum_err(id, 20, "Expected [worker, job_id, nonce_hex]").as_bytes()).await;
                                    continue;
                                }
                                let worker = arr[0].as_str().unwrap_or(fallback_worker);
                                if worker.is_empty() && authorized_worker.is_none() {
                                    let _ = writer.write_all(stratum_err(id, 24, "Unauthorized worker").as_bytes()).await;
                                    continue;
                                }
                                let Some(job_id) = arr[1].as_str() else {
                                    let _ = writer.write_all(stratum_err(id, 20, "Invalid job_id").as_bytes()).await;
                                    continue;
                                };
                                let Some(nonce_hex) = arr[2].as_str() else {
                                    let _ = writer.write_all(stratum_err(id, 20, "Invalid nonce").as_bytes()).await;
                                    continue;
                                };
                                let out = match state.handle_submit(worker, job_id, nonce_hex).await {
                                    Ok(()) => stratum_ok(id, Value::Bool(true)),
                                    Err((code, msg)) => stratum_err(id, code, msg),
                                };
                                if writer.write_all(out.as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                            _ => {
                                let _ = writer.write_all(stratum_err(id, 20, "Unsupported method").as_bytes()).await;
                            }
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        warn!("Read error from {}: {}", peer, e);
                        break;
                    }
                }
            }
            notify_res = notify_rx.recv() => {
                match notify_res {
                    Ok(line) => {
                        if authorized_worker.is_some() && writer.write_all(line.as_bytes()).await.is_err() {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(skipped)) => {
                        warn!("Miner {} lagged by {} notifications; resyncing latest job", peer, skipped);
                        if authorized_worker.is_some() {
                            if let Some(latest) = state.latest_notify().await {
                                if writer.write_all(latest.as_bytes()).await.is_err() {
                                    break;
                                }
                            }
                        }
                    }
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
    info!("Miner disconnected: {} (session={})", peer, sid);
}

async fn run_template_poller(
    rpc_url: String,
    pay_address: Address,
    extra_data: Vec<u8>,
    fixed_share_target: Option<Uint256>,
    share_multiplier: u64,
    poll_interval: Duration,
    allow_not_synced: bool,
    grpc_holder: Arc<GrpcSubmitter>,
    state: Arc<BridgeState>,
) {
    let mut synced_warned = false;
    loop {
        let client_opt = grpc_holder.client.read().await.clone();
        let client = match client_opt {
            Some(c) => c,
            None => match GrpcClient::connect(rpc_url.clone()).await {
                Ok(c) => {
                    info!("Connected to zyanyad gRPC at {}", rpc_url);
                    *grpc_holder.client.write().await = Some(c.clone());
                    c
                }
                Err(e) => {
                    warn!("gRPC connect to {} failed: {}; retrying...", rpc_url, e);
                    tokio::time::sleep(Duration::from_secs(2)).await;
                    continue;
                }
            },
        };

        match client.get_block_template(pay_address.clone(), extra_data.clone()).await {
            Ok(resp) => {
                if !resp.is_synced && !allow_not_synced {
                    if !synced_warned {
                        warn!("zyanyad is not synced yet; waiting (pass --allow-not-synced for devnet)");
                        synced_warned = true;
                    }
                } else {
                    synced_warned = false;
                    state
                        .push_template(resp.block, fixed_share_target, share_multiplier)
                        .await;
                }
            }
            Err(e) => {
                warn!("get_block_template failed: {}; reconnecting...", e);
                *grpc_holder.client.write().await = None;
            }
        }

        tokio::time::sleep(poll_interval).await;
    }
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    init_logger(cli.debug);

    let pay_address = Address::try_from(cli.mining_address.as_str())
        .map_err(|e| format!("Invalid --mining-address '{}': {}", cli.mining_address, e))?;
    let fixed_share_target = cli
        .share_target
        .as_deref()
        .map(parse_share_target_hex)
        .transpose()?;
    let rpc_url = normalize_grpc_url(&cli.rpcserver);

    let submitter = Arc::new(GrpcSubmitter { client: RwLock::new(None) });
    let state = Arc::new(BridgeState::new(submitter.clone()));

    let listener = TcpListener::bind(&cli.listen).await?;
    info!(
        "zyanya-stratum-bridge listening on {} (rpc={}, payout={})",
        cli.listen, rpc_url, cli.mining_address
    );

    tokio::spawn(run_template_poller(
        rpc_url,
        pay_address,
        cli.extra_data.into_bytes(),
        fixed_share_target,
        cli.share_target_multiplier,
        Duration::from_millis(cli.poll_interval_ms.max(100)),
        cli.allow_not_synced,
        submitter,
        Arc::clone(&state),
    ));

    loop {
        tokio::select! {
            accept_res = listener.accept() => {
                match accept_res {
                    Ok((stream, peer)) => {
                        tokio::spawn(handle_miner_connection(stream, peer, Arc::clone(&state)));
                    }
                    Err(e) => warn!("TCP accept failed: {}", e),
                }
            }
            _ = tokio::signal::ctrl_c() => {
                info!("Shutdown requested; stopping bridge");
                break;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex as StdMutex;
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
    use zyanya_hashes::Hash;

    struct MockSubmitter {
        submitted: StdMutex<Vec<RpcRawBlock>>,
    }

    #[async_trait::async_trait]
    impl BlockSubmitter for MockSubmitter {
        async fn submit_block(&self, block: RpcRawBlock) -> Result<(), String> {
            self.submitted.lock().unwrap().push(block);
            Ok(())
        }
    }

    fn sample_raw_block(bits: u32) -> RpcRawBlock {
        let header = RpcRawHeader {
            version: 0,
            parents_by_level: vec![vec![Hash::from_bytes([0x11; 32])]],
            hash_merkle_root: Hash::from_bytes([0x22; 32]),
            accepted_id_merkle_root: Hash::from_bytes([0x33; 32]),
            utxo_commitment: Hash::from_bytes([0x44; 32]),
            timestamp: 1_770_000_001_000,
            bits,
            nonce: 0,
            daa_score: 1,
            blue_work: 123456.into(),
            blue_score: 1,
            pruning_point: Hash::from_bytes([0x55; 32]),
        };
        RpcRawBlock { header, transactions: vec![] }
    }

    #[test]
    fn test_wire_block_serialization_matches_miner_proto() {
        let raw = sample_raw_block(0x207f_ffff);
        let wire = WireRpcBlock::from_raw_header(&raw.header);
        let val = serde_json::to_value(&wire).unwrap();
        let hdr = val.get("header").unwrap();
        assert_eq!(hdr.get("blue_work").and_then(|v| v.as_str()), Some("1e240"));
        assert_eq!(hdr.get("bits").and_then(|v| v.as_u64()), Some(0x207f_ffff));
        assert_eq!(hdr.get("daa_score").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(hdr.get("blue_score").and_then(|v| v.as_u64()), Some(1));
        assert_eq!(hdr.get("pruning_point").and_then(|v| v.as_str()), Some(Hash::from_bytes([0x55; 32]).to_string().as_str()));
        let parent_hashes = hdr["parents"][0]["parent_hashes"].as_array().unwrap();
        assert_eq!(parent_hashes[0].as_str().unwrap(), Hash::from_bytes([0x11; 32]).to_string());
        assert!(val.get("transactions").unwrap().as_array().unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_stratum_session_accepts_valid_and_rejects_bad_share() {
        let submitter = Arc::new(MockSubmitter {
            submitted: StdMutex::new(Vec::new()),
        });
        let state = Arc::new(BridgeState::new(submitter.clone()));

        // Use easy target (0x207fffff) where nonce 42 passes AstroBWTv3 + HeavyHash.
        let raw = sample_raw_block(0x207f_ffff);
        let mut hard_low_nonce = 0u64;
        let core_header: Header = (&raw.header).into();
        let pow_state = PowState::new(&core_header);
        while pow_state.check_pow(hard_low_nonce).0 {
            hard_low_nonce += 1;
        }
        // Find a valid nonce (42 is valid for bits=0x207fffff).
        assert!(pow_state.check_pow(42).0, "expected nonce 42 to satisfy easy target");

        let job_id = state.push_template(raw, None, 1).await.unwrap();

        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let srv_state = Arc::clone(&state);
        tokio::spawn(async move {
            let (sock, peer) = listener.accept().await.unwrap();
            handle_miner_connection(sock, peer, srv_state).await;
        });

        let client = TcpStream::connect(addr).await.unwrap();
        let (r, mut w) = client.into_split();
        let mut lines = BufReader::new(r).lines();

        // 1. subscribe
        w.write_all(b"{\"id\":1,\"method\":\"mining.subscribe\",\"params\":[\"zyanya-miner/0.3.18\"]}\n")
            .await
            .unwrap();
        let sub: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert!(sub["error"].is_null());

        // 2. authorize -> immediately receives mining.notify
        w.write_all(b"{\"id\":2,\"method\":\"mining.authorize\",\"params\":[\"zyanyadev:worker1\",\"x\"]}\n")
            .await
            .unwrap();
        let auth: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(auth["result"], Value::Bool(true));

        let notify: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(notify["method"], "mining.notify");
        assert_eq!(notify["params"][0], job_id);
        assert_eq!(notify["params"][2].as_str().unwrap().len(), 64);

        // 3. submit valid share & block solution (nonce = 42 = 0x2a)
        let sub_valid = format!(
            "{{\"id\":10,\"method\":\"mining.submit\",\"params\":[\"zyanyadev:worker1\",\"{}\",\"2a\"]}}\n",
            job_id
        );
        w.write_all(sub_valid.as_bytes()).await.unwrap();
        let ok_resp: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(ok_resp["result"], Value::Bool(true));
        assert_eq!(submitter.submitted.lock().unwrap().len(), 1);
        assert_eq!(submitter.submitted.lock().unwrap()[0].header.nonce, 42);

        // 4. duplicate share -> error 22
        w.write_all(sub_valid.as_bytes()).await.unwrap();
        let dup_resp: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(dup_resp["error"][0], 22);

        // 5. above-target share -> error 23
        let sub_bad = format!(
            "{{\"id\":11,\"method\":\"mining.submit\",\"params\":[\"zyanyadev:worker1\",\"{}\",\"{:x}\"]}}\n",
            job_id, hard_low_nonce
        );
        w.write_all(sub_bad.as_bytes()).await.unwrap();
        let bad_resp: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(bad_resp["error"][0], 23);

        // 6. unknown job -> error 21
        w.write_all(b"{\"id\":12,\"method\":\"mining.submit\",\"params\":[\"zyanyadev:worker1\",\"deadbeef\",\"1\"]}\n")
            .await
            .unwrap();
        let stale_resp: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(stale_resp["error"][0], 21);
    }
}
