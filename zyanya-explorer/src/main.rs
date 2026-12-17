mod api;
mod client;
mod web;

use crate::api::*;
use crate::client::RpcClientManager;
use axum::{
    body::Body,
    extract::{ConnectInfo, Request, State},
    http::{header, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::Response,
    routing::{get, post},
    Router,
};
use clap::Parser;
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Instant;
use tokio::net::TcpListener;
use tokio::sync::Mutex;

/// F-L-29: Per-IP rate limiter state (100 req/sec fixed window).
type RateLimitState = Arc<Mutex<HashMap<IpAddr, (Instant, u32)>>>;

/// F-L-29: Rate-limit middleware — 100 requests per second per IP.
async fn rate_limit(
    State(state): State<RateLimitState>,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    req: Request,
    next: Next,
) -> Response {
    let ip = addr.ip();
    let mut map = state.lock().await;
    let now = Instant::now();
    let entry = map.entry(ip).or_insert((now, 0));
    if now.duration_since(entry.0).as_secs() >= 1 {
        *entry = (now, 0);
    }
    entry.1 += 1;
    if entry.1 > 100 {
        drop(map);
        return Response::builder()
            .status(StatusCode::TOO_MANY_REQUESTS)
            .body(Body::from(
                "rate limit exceeded
",
            ))
            .unwrap();
    }
    drop(map);
    next.run(req).await
}

/// F-L-33: Security headers middleware with API cache busting.
async fn security_headers(req: Request, next: Next) -> Response {
    let is_api = req.uri().path().starts_with("/api/") || req.uri().path().starts_with("/mcp");
    let mut resp = next.run(req).await;
    resp.headers_mut().insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    resp.headers_mut().insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    if is_api {
        resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store, no-cache, must-revalidate"));
        resp.headers_mut().insert(header::PRAGMA, HeaderValue::from_static("no-cache"));
    }
    resp
}

#[derive(Parser, Debug)]
#[command(
    name = "zyanya-explorer",
    author = "Zyanya Developers",
    version,
    about = "Zyanya Block Explorer and IPv6-only Website Server"
)]
struct Cli {
    /// Server listen address (IPv6 ONLY, e.g. [::]:8098)
    #[arg(short, long, default_value = "[::]:8098")]
    listen: String,

    /// Zyanya node gRPC server address (e.g. 127.0.0.1:18610 or [::1]:18610)
    #[arg(short, long, default_value = "127.0.0.1:18610")]
    rpcserver: String,

    /// Expose only read-only /api/stats and /healthz (ideal for public seed nodes)
    #[arg(long, default_value_t = false)]
    stats_only: bool,
}

/// F-M-31: Same-origin CORS policy for the explorer API.
///
/// Reflects the request `Origin` back as `Access-Control-Allow-Origin` only when
/// the origin's host:port matches the request `Host` header (i.e. same-origin).
/// Never emits `Access-Control-Allow-Origin: *`. Handles `OPTIONS` preflight with
/// a 204 response carrying the allowed methods/headers.
async fn cors_same_origin(req: Request, next: Next) -> Response {
    // Determine the request's Host (authority).
    let host = req.headers().get(header::HOST).cloned();

    // Gather the Origin header if present.
    let origin = req.headers().get(header::ORIGIN).cloned();

    // Same-origin check: does the Origin's authority match the Host authority?
    let same_origin = match (origin.as_ref(), host.as_ref()) {
        (Some(origin_val), Some(host_val)) => {
            // Origin is a full URL (e.g. http://[::]:8098); extract its authority.
            origin_val
                .to_str()
                .ok()
                .and_then(|o| o.split("//").nth(1))
                .map(|authority| authority == host_val.to_str().unwrap_or(""))
                .unwrap_or(false)
        }
        _ => false,
    };

    // Handle CORS preflight.
    if req.method() == axum::http::Method::OPTIONS {
        let mut resp = Response::new(Body::empty());
        *resp.status_mut() = StatusCode::NO_CONTENT;
        if same_origin {
            if let Some(origin) = origin {
                resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
            }
            resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_METHODS, HeaderValue::from_static("GET, POST, OPTIONS"));
            resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("Content-Type"));
            resp.headers_mut().insert(header::VARY, HeaderValue::from_static("Origin"));
        }
        return resp;
    }

    // Forward the request and annotate the response for same-origin callers.
    let mut resp = next.run(req).await;
    if same_origin {
        if let Some(origin) = origin {
            resp.headers_mut().insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, origin);
            resp.headers_mut().insert(header::VARY, HeaderValue::from_static("Origin"));
        }
    }
    resp
}

fn create_listener(addr_str: &str) -> Result<TcpListener, Box<dyn std::error::Error>> {
    let addr: SocketAddr = addr_str.parse()?;
    let domain = if addr.is_ipv6() { Domain::IPV6 } else { Domain::IPV4 };
    let socket = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
    socket.set_reuse_address(true)?;

    if addr.is_ipv6() {
        // Try dual-stack first; if IPv4 port is already claimed by a proxy (e.g. socat),
        // fallback to IPv6-only binding (IPV6_V6ONLY=true) to coexist smoothly.
        let _ = socket.set_only_v6(false);
        if let Err(_) = socket.bind(&addr.into()) {
            let socket_v6 = Socket::new(domain, Type::STREAM, Some(Protocol::TCP))?;
            socket_v6.set_reuse_address(true)?;
            let _ = socket_v6.set_only_v6(true);
            socket_v6.bind(&addr.into())?;
            socket_v6.listen(1024)?;
            let std_listener: std::net::TcpListener = socket_v6.into();
            std_listener.set_nonblocking(true)?;
            return Ok(TcpListener::from_std(std_listener)?);
        }
    } else {
        socket.bind(&addr.into())?;
    }

    socket.listen(1024)?;
    let std_listener: std::net::TcpListener = socket.into();
    std_listener.set_nonblocking(true)?;
    let listener = TcpListener::from_std(std_listener)?;
    Ok(listener)
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    println!("===============================================================");
    println!("  ZYANYA BLOCK EXPLORER + IPv6-ONLY WEBSITE (PHASE 3)");
    println!("  The Ghost in the IPv6 Machine • Forever. Always.");
    println!("===============================================================");
    println!(" [!] Binding listener socket on {}", cli.listen);
    println!(" [*] Connecting to Zyanya Node gRPC at {}", cli.rpcserver);

    let listener = match create_listener(&cli.listen) {
        Ok(l) => {
            println!(" [✓] Successfully bound socket {}", cli.listen);
            l
        }
        Err(err) => {
            eprintln!(" [✗] Failed to bind socket {}: {}", cli.listen, err);
            return Err(err);
        }
    };

    let client_mgr = Arc::new(RpcClientManager::with_stats_only(cli.rpcserver.clone(), cli.stats_only));
    let write_state = if cli.stats_only || !is_write_enabled() { "disabled" } else { "ENABLED" };
    println!(
        " [*] Mode: {} | Explorer write endpoints: {}",
        if cli.stats_only { "stats-only" } else { "explorer" },
        write_state
    );

    // Test connection
    match client_mgr.ensure_connected().await {
        Ok(_) => println!(" [✓] Zyanya Node gRPC connected successfully"),
        Err(e) => eprintln!(" [!] Warning: Node RPC connection pending ({})", e),
    }

    // F-L-29: per-IP rate limiter state (100 req/sec).
    let rate_limit_state: RateLimitState = Arc::new(Mutex::new(HashMap::new()));
    let app = build_router(client_mgr, cli.stats_only, rate_limit_state);

    println!(" [*] Server running at http://{}/", cli.listen);
    println!("===============================================================");

    axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await?;

    Ok(())
}

fn build_router(client_mgr: Arc<RpcClientManager>, stats_only: bool, rate_limit_state: RateLimitState) -> Router {
    let routes = if stats_only {
        Router::new()
            .route("/api/stats", get(api_stats_handler))
            .route("/healthz", get(healthz_handler))
            .route("/v2/zyanya/:network/:tls/wrpc/:encoding", get(wrpc_resolver_handler))
    } else {
        Router::new()
            .route("/", get(landing_handler))
            .route("/v2/zyanya/:network/:tls/wrpc/:encoding", get(wrpc_resolver_handler))
            .route("/explorer", get(explorer_handler))
            .route("/dag", get(dag_page_handler))
            .route("/launch", get(launch_handler))
            .route("/token/:address", get(token_handler))
            .route("/token-icons/:filename", get(token_icon_handler))
            .route("/tools", get(tools_handler))
            .route("/testnet", get(testnet_handler))
            .route("/future", get(future_handler))
            .route("/agents", get(agents_handler))
            .route("/docs", get(docs_handler))
            .route("/llms.txt", get(llms_txt_handler))
            .route("/llms.md", get(llms_md_handler))
            .route("/mcp.json", get(mcp_json_handler))
            .route("/mcp/rpc", post(mcp_rpc_handler).get(mcp_json_handler))
            .route("/api/mcp/execute", post(mcp_rpc_handler))
            .route("/webmcp.js", get(webmcp_js_handler))
            .route("/style.css", get(style_css_handler))
            .route("/shared.js", get(shared_js_handler))
            .route("/brand/:asset", get(brand_asset_handler))
            .route("/api/info", get(api_info_handler))
            .route("/api/stats", get(api_stats_handler))
            .route("/healthz", get(healthz_handler))
            .route("/api/blocks", get(api_blocks_handler))
            .route("/api/block/:hash", get(api_block_handler))
            .route("/api/contract/:address/code", get(api_contract_code_handler))
            .route("/api/contract/:address/state", get(api_contract_state_handler))
            .route("/api/contracts", get(api_contracts_handler))
            .route("/api/tokens", get(api_tokens_handler))
            .route("/api/token/:address/metadata", get(token_metadata_handler))
            .route("/api/dex", get(api_dex_handler).post(api_dex_reserves_post_handler))
            .route("/api/dexes", get(api_dex_handler))
            .route("/api/dag", get(api_dag_handler))
            .route("/api/token-balance", get(api_token_balance_handler).post(api_token_balance_post_handler))
            .route("/api/dex-reserves", get(api_dex_reserves_handler).post(api_dex_reserves_post_handler))
            .route("/api/deploy-contract", post(api_deploy_contract_handler))
            .route("/api/invoke-contract", post(api_invoke_contract_handler))
            .route("/api/call-contract", post(api_call_contract_handler))
            .route("/api/deploy-token", post(api_deploy_token_handler))
            .route("/api/unsigned-deploy-token", post(api_unsigned_deploy_token_handler))
            .route("/api/unsigned-buy", post(api_unsigned_buy_handler))
            .route("/api/unsigned-sell", post(api_unsigned_sell_handler))
            .route("/api/submit-signed-tx", post(api_submit_signed_tx_handler))
            .route("/api/token-transfer", post(api_token_transfer_handler))
            .route("/api/swap-on-dex", post(api_swap_on_dex_handler))
            .route("/api/compile-contract", post(api_compile_contract_handler))
            .route("/api/staking-info", get(api_staking_info_handler))
            .route("/api/stake", post(api_stake_handler))
            .route("/api/unstake", post(api_unstake_handler))
            .route("/api/claim-rewards", post(api_claim_rewards_handler))
            .route("/api/add-liquidity", post(api_add_liquidity_handler))
            .route("/api/remove-liquidity", post(api_remove_liquidity_handler))
    };

    routes
        .with_state(client_mgr)
        // F-M-31: enforce a same-origin CORS policy on all routes. Never emits
        // `Access-Control-Allow-Origin: *`.
        .layer(middleware::from_fn(security_headers))
        .layer(middleware::from_fn_with_state(rate_limit_state, rate_limit))
        .layer(middleware::from_fn(cors_same_origin))
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    async fn send_raw_http(addr: SocketAddr, req_str: &str) -> String {
        let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
        stream.write_all(req_str.as_bytes()).await.unwrap();
        stream.flush().await.unwrap();
        let mut buf = Vec::new();
        stream.read_to_end(&mut buf).await.unwrap();
        String::from_utf8_lossy(&buf).into_owned()
    }

    #[tokio::test]
    async fn test_stats_only_router_surface() {
        let listener = create_listener("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let client_mgr = Arc::new(RpcClientManager::with_stats_only("127.0.0.1:18610".to_string(), true));
        let app = build_router(client_mgr, true, Arc::new(Mutex::new(HashMap::new())));

        let srv = tokio::spawn(async move {
            let _ = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).await;
        });

        let r_health = send_raw_http(addr, &format!("GET /healthz HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n", addr)).await;
        assert!(r_health.starts_with("HTTP/1.1 200 OK"), "unexpected healthz: {}", r_health);
        assert!(r_health.contains("\"status\":\"ok\""));

        let r_post_stats = send_raw_http(addr, &format!("POST /api/stats HTTP/1.1\r\nHost: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", addr)).await;
        assert!(r_post_stats.starts_with("HTTP/1.1 405 Method Not Allowed"), "unexpected post stats: {}", r_post_stats);

        let r_deploy = send_raw_http(addr, &format!("POST /api/deploy-contract HTTP/1.1\r\nHost: {}\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}", addr)).await;
        assert!(r_deploy.starts_with("HTTP/1.1 404 Not Found"), "unexpected deploy in stats-only: {}", r_deploy);

        srv.abort();
    }
}
