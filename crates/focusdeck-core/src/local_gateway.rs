//! XyzCode Local Unified API & MCP Gateway + P2 Encrypted Remote Approval Bridge.
//!
//! 100% Pure Rust `tokio::net::TcpListener` HTTP/1.1 server — ZERO external web framework,
//! ZERO JavaScript/HTML source files (`NonRustCodeFiles=0`), OFF by default:
//! - Binds loopback `127.0.0.1:17830` by default (optional LAN opt-in ONLY when remote bridge enabled).
//! - CSRF Hardening: rejects ANY request carrying an `Origin` header or non-local `Host` (unless
//!   explicitly authenticated via paired remote device token on `/remote/*`).
//! - Scoped Revocable Bearer Tokens: stored ONLY as SHA-256 hashes in `api-tokens.json`; plaintext
//!   token (`xyz_live_...`) is returned ONCE at creation.
//! - Scopes: `read`, `chat`, `bank`, `oracle`, `approval`.
//! - Endpoints:
//!   - `GET  /v1/health` (loopback health probe)
//!   - `GET  /v1/status` (scope `read`)
//!   - `GET  /v1/bank` (scope `bank` or `read`)
//!   - `GET  /v1/oracle` (scope `oracle` or `read`)
//!   - `GET  /v1/outbox` (scope `approval` or `read`)
//!   - `POST /v1/outbox/{id}/decide` (scope `approval`)
//!   - `POST /v1/steer` (scope `chat`) — mid-flight steer injection without aborting!
//!   - `POST /v1/events` (scope `chat` or `events`) — strictly tagged `external_untrusted`, NEVER writes memory!
//!   - `POST /mcp` (JSON-RPC 2.0 Streamable HTTP MCP server exposing XyzCode tools!)
//!   - `GET  /compat/openai/v1/models` & `POST /compat/openai/v1/chat/completions` (scope `chat`)
//!   - `POST /remote/pair/claim` (one-time 6-digit pairing code -> issues paired device HMAC token!)
//!   - `GET  /remote/status` & `POST /remote/outbox/{id}/decide` & `POST /remote/pet/interact`
//!     (HMAC-SHA256 signed paired remote device bridge for mobile/LAN remote approval!)

use crate::capabilities::InputTrustSource;
use crate::orchestrator::FocusOrchestrator;
use crate::secrets_vault::sha256_hex;
use anyhow::{anyhow, Result};
use chrono::{DateTime, Duration, Utc};
use hmac::{Hmac, Mac};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering, Arc, Mutex, OnceLock};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot;
use uuid::Uuid;

type HmacSha256 = Hmac<Sha256>;

fn pairing_mutex() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

fn replay_cache() -> &'static Mutex<HashMap<String, i64>> {
    static CACHE: OnceLock<Mutex<HashMap<String, i64>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn constant_time_str_eq(a: &str, b: &str) -> bool {
    let (ab, bb) = (a.as_bytes(), b.as_bytes());
    if ab.len() != bb.len() {
        return false;
    }
    let mut diff: u8 = 0;
    for (&x, &y) in ab.iter().zip(bb.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

pub const DEFAULT_GATEWAY_PORT: u16 = 17830;

/// Best-effort local LAN IPv4 discovery for mobile QR/PWA pairing (0 network packets sent, <0.1ms).
pub fn detect_lan_ipv4() -> Option<String> {
    let sock = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    let ip = sock.local_addr().ok()?.ip();
    if ip.is_ipv4() && !ip.is_loopback() {
        Some(ip.to_string())
    } else {
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApiTokenRecord {
    pub id: String,
    pub label: String,
    pub token_prefix: String,
    pub token_sha256: String,
    pub scopes: Vec<String>,
    pub created_at: String,
    pub revoked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CreatedApiToken {
    pub record: ApiTokenRecord,
    /// Shown ONCE at creation; never persisted in plaintext!
    pub plaintext_token: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairingCodeTicket {
    pub code: String,
    pub created_at: String,
    pub expires_at: String,
    pub used: bool,
    #[serde(default)]
    pub failed_attempts: u8,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PairedRemoteDevice {
    pub device_id: String,
    pub device_name: String,
    pub token_sha256: String,
    pub signing_secret_hex: String,
    pub paired_at: String,
    pub revoked: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
struct RemotePairingStore {
    pending_ticket: Option<PairingCodeTicket>,
    devices: Vec<PairedRemoteDevice>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExternalEventItem {
    pub id: String,
    pub source: String,
    pub trust_tag: String,
    pub summary: String,
    pub received_at: String,
}

pub struct GatewayHandle {
    pub addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
}

impl GatewayHandle {
    pub fn stop(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
    }
}

// ============================================================================
// Scoped API Token Store (SHA-256 hash only)
// ============================================================================

fn tokens_file(state_dir: &Path) -> PathBuf {
    state_dir.join("api-tokens.json")
}

fn load_tokens(state_dir: &Path) -> Vec<ApiTokenRecord> {
    let p = tokens_file(state_dir);
    let Ok(raw) = std::fs::read_to_string(p) else {
        return vec![];
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_tokens(state_dir: &Path, list: &[ApiTokenRecord]) -> Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(tokens_file(state_dir), serde_json::to_string_pretty(list)?)?;
    Ok(())
}

pub fn create_scoped_api_token(
    state_dir: &Path,
    label: &str,
    scopes: Vec<String>,
) -> Result<CreatedApiToken> {
    let clean_label = if label.trim().is_empty() {
        "本地客户端".to_string()
    } else {
        label.trim().to_string()
    };
    let clean_scopes: Vec<String> = if scopes.is_empty() {
        vec!["read".into(), "bank".into(), "oracle".into()]
    } else {
        scopes
            .into_iter()
            .map(|s| s.trim().to_ascii_lowercase())
            .filter(|s| !s.is_empty())
            .collect()
    };
    let secret_part = format!(
        "{}{}",
        Uuid::new_v4().simple(),
        &Uuid::new_v4().simple().to_string()[..12]
    );
    let plaintext = format!("xyz_live_{}", secret_part);
    let hash = sha256_hex(plaintext.as_bytes());
    let record = ApiTokenRecord {
        id: format!("tok_{}", &Uuid::new_v4().simple().to_string()[..8]),
        label: clean_label,
        token_prefix: format!("{}…", &plaintext[..14]),
        token_sha256: hash,
        scopes: clean_scopes,
        created_at: Utc::now().to_rfc3339(),
        revoked: false,
    };
    let mut list = load_tokens(state_dir);
    list.insert(0, record.clone());
    save_tokens(state_dir, &list)?;
    Ok(CreatedApiToken {
        record,
        plaintext_token: plaintext,
    })
}

pub fn list_api_tokens(state_dir: &Path) -> Vec<ApiTokenRecord> {
    load_tokens(state_dir)
}

pub fn revoke_api_token(state_dir: &Path, token_id: &str) -> Result<bool> {
    let mut list = load_tokens(state_dir);
    let mut changed = false;
    for t in &mut list {
        if t.id == token_id && !t.revoked {
            t.revoked = true;
            changed = true;
        }
    }
    if changed {
        save_tokens(state_dir, &list)?;
    }
    Ok(changed)
}

fn token_has_scope(tok: &ApiTokenRecord, required_scope: &str) -> bool {
    tok.scopes
        .iter()
        .any(|s| s == "*" || s.eq_ignore_ascii_case(required_scope))
}

fn verify_bearer_token_any(
    state_dir: &Path,
    bearer: &str,
    allowed_scopes: &[&str],
) -> Option<ApiTokenRecord> {
    let hash = sha256_hex(bearer.trim().as_bytes());
    let list = load_tokens(state_dir);
    list.into_iter().find(|t| {
        !t.revoked
            && constant_time_str_eq(&t.token_sha256, &hash)
            && allowed_scopes.iter().any(|s| token_has_scope(t, s))
    })
}

#[cfg(test)]
fn verify_bearer_token(state_dir: &Path, bearer: &str, required_scope: &str) -> Option<ApiTokenRecord> {
    verify_bearer_token_any(state_dir, bearer, &[required_scope])
}

#[cfg(test)]
fn required_scope_for_mcp_body(body: &str) -> &'static str {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return "read";
    };
    if v.get("method").and_then(|m| m.as_str()) != Some("tools/call") {
        return "read";
    }
    let tool = v
        .pointer("/params/name")
        .and_then(|n| n.as_str())
        .unwrap_or("");
    match tool {
        "xyzcode_steer" => "chat",
        "xyzcode_memory_retain" | "xyzcode_memory_retract" => "memory_write",
        _ => "read",
    }
}

fn allowed_scopes_for_mcp_body(body: &str) -> &'static [&'static str] {
    let Ok(v) = serde_json::from_str::<Value>(body) else {
        return &["read"];
    };
    if v.get("method").and_then(|m| m.as_str()) != Some("tools/call") {
        return &["read"];
    }
    let tool = v
        .pointer("/params/name")
        .and_then(|n| n.as_str())
        .unwrap_or("");
    match tool {
        "xyzcode_steer" => &["chat"],
        "xyzcode_memory_retain" | "xyzcode_memory_retract" => &["memory_write"],
        "xyzcode_bank_search" => &["bank", "read"],
        "xyzcode_oracle_status" => &["oracle", "read"],
        _ => &["read"],
    }
}

// ============================================================================
// P2 Encrypted Remote Approval Pairing Bridge (6-digit one-time code + HMAC)
// ============================================================================

fn pairing_file(state_dir: &Path) -> PathBuf {
    state_dir.join("remote-pairing.json")
}

fn load_pairing(state_dir: &Path) -> RemotePairingStore {
    let Ok(raw) = std::fs::read_to_string(pairing_file(state_dir)) else {
        return RemotePairingStore::default();
    };
    serde_json::from_str(&raw).unwrap_or_default()
}

fn save_pairing(state_dir: &Path, st: &RemotePairingStore) -> Result<()> {
    std::fs::create_dir_all(state_dir)?;
    std::fs::write(pairing_file(state_dir), serde_json::to_string_pretty(st)?)?;
    Ok(())
}

/// Generates a 6-digit one-time pairing code valid for 5 minutes.
pub fn generate_remote_pairing_code(state_dir: &Path) -> Result<PairingCodeTicket> {
    let _guard = pairing_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let bytes = Uuid::new_v4();
    let num = u32::from_be_bytes([
        bytes.as_bytes()[0],
        bytes.as_bytes()[1],
        bytes.as_bytes()[2],
        bytes.as_bytes()[3],
    ]) % 900_000
        + 100_000;
    let now = Utc::now();
    let ticket = PairingCodeTicket {
        code: format!("{:06}", num),
        created_at: now.to_rfc3339(),
        expires_at: (now + Duration::minutes(5)).to_rfc3339(),
        used: false,
        failed_attempts: 0,
    };
    let mut st = load_pairing(state_dir);
    st.pending_ticket = Some(ticket.clone());
    save_pairing(state_dir, &st)?;
    Ok(ticket)
}

pub fn list_paired_devices(state_dir: &Path) -> (Option<PairingCodeTicket>, Vec<PairedRemoteDevice>) {
    let st = load_pairing(state_dir);
    let ticket = st.pending_ticket.filter(|t| {
        !t.used
            && DateTime::parse_from_rfc3339(&t.expires_at)
                .map(|dt| dt.with_timezone(&Utc) > Utc::now())
                .unwrap_or(false)
    });
    (ticket, st.devices)
}

pub fn revoke_paired_device(state_dir: &Path, device_id: &str) -> Result<bool> {
    let mut st = load_pairing(state_dir);
    let mut changed = false;
    for d in &mut st.devices {
        if d.device_id == device_id && !d.revoked {
            d.revoked = true;
            changed = true;
        }
    }
    if changed {
        save_pairing(state_dir, &st)?;
    }
    Ok(changed)
}

/// Exchanges a valid 6-digit one-time pairing code for a paired remote device token + HMAC signing key.
/// Mutex-serialized and auto-invalidates the ticket after 5 consecutive wrong guesses (anti-bruteforce).
pub fn claim_remote_pairing_code(
    state_dir: &Path,
    code: &str,
    device_name: &str,
) -> Result<(PairedRemoteDevice, String)> {
    let _guard = pairing_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let mut st = load_pairing(state_dir);
    let Some(ticket) = st.pending_ticket.as_mut() else {
        return Err(anyhow!("当前没有有效的配对码，请在 XyzCode 桌面端重新生成"));
    };
    if ticket.used {
        return Err(anyhow!("该配对码已被使用或已失效"));
    }
    let expired = DateTime::parse_from_rfc3339(&ticket.expires_at)
        .map(|dt| dt.with_timezone(&Utc) <= Utc::now())
        .unwrap_or(true);
    if expired {
        ticket.used = true;
        let _ = save_pairing(state_dir, &st);
        return Err(anyhow!("配对码已过期（5 分钟有效）"));
    }
    if !constant_time_str_eq(&ticket.code, code.trim()) {
        ticket.failed_attempts = ticket.failed_attempts.saturating_add(1);
        if ticket.failed_attempts >= 5 {
            ticket.used = true;
            let _ = save_pairing(state_dir, &st);
            return Err(anyhow!("配对码连续输错 5 次已自动作废，请在桌面端重新生成"));
        }
        let _ = save_pairing(state_dir, &st);
        return Err(anyhow!("6 位配对码不匹配"));
    }
    ticket.used = true;

    let remote_token = format!("xyz_rem_{}", Uuid::new_v4().simple());
    let signing_secret_hex = format!(
        "{}{}",
        Uuid::new_v4().simple(),
        Uuid::new_v4().simple()
    );
    let dev = PairedRemoteDevice {
        device_id: format!("dev_{}", &Uuid::new_v4().simple().to_string()[..8]),
        device_name: if device_name.trim().is_empty() {
            "远端移动端".into()
        } else {
            device_name.trim().to_string()
        },
        token_sha256: sha256_hex(remote_token.as_bytes()),
        signing_secret_hex,
        paired_at: Utc::now().to_rfc3339(),
        revoked: false,
    };
    st.devices.insert(0, dev.clone());
    save_pairing(state_dir, &st)?;
    Ok((dev, remote_token))
}

/// Computes `HMAC-SHA256(signing_secret, method + "\n" + path + "\n" + body)` hex signature for remote bridge calls.
pub fn sign_remote_request(signing_secret_hex: &str, method: &str, path: &str, body: &str) -> String {
    let mut mac = HmacSha256::new_from_slice(signing_secret_hex.as_bytes()).expect("HMAC key");
    mac.update(method.as_bytes());
    mac.update(b"\n");
    mac.update(path.as_bytes());
    mac.update(b"\n");
    mac.update(body.as_bytes());
    let bytes = mac.finalize().into_bytes();
    let mut s = String::with_capacity(64);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

/// Computes timestamp-bound `HMAC-SHA256(signing_secret, ts + "\n" + method + "\n" + path + "\n" + body)`
/// to prevent LAN replay attacks (`X-XyzCode-Timestamp` ±60s window).
pub fn sign_remote_request_with_timestamp(
    signing_secret_hex: &str,
    method: &str,
    path: &str,
    body: &str,
    timestamp_secs: i64,
) -> String {
    let mut mac = HmacSha256::new_from_slice(signing_secret_hex.as_bytes()).expect("HMAC key");
    mac.update(timestamp_secs.to_string().as_bytes());
    mac.update(b"\n");
    mac.update(method.as_bytes());
    mac.update(b"\n");
    mac.update(path.as_bytes());
    mac.update(b"\n");
    mac.update(body.as_bytes());
    let bytes = mac.finalize().into_bytes();
    let mut s = String::with_capacity(64);
    for b in bytes {
        s.push_str(&format!("{:02x}", b));
    }
    s
}

fn check_and_record_remote_replay(device_id: &str, sig_lower: &str, now_ts: i64) -> bool {
    let mut cache = replay_cache().lock().unwrap_or_else(|e| e.into_inner());
    cache.retain(|_, &mut seen_ts| now_ts - seen_ts <= 120);
    let key = format!("{}:{}", device_id, sig_lower);
    if cache.contains_key(&key) {
        return false;
    }
    cache.insert(key, now_ts);
    true
}

fn verify_remote_device(
    state_dir: &Path,
    bearer: &str,
    signature_hdr: Option<&str>,
    timestamp_hdr: Option<&str>,
    method: &str,
    path: &str,
    body: &str,
) -> Option<PairedRemoteDevice> {
    let hash = sha256_hex(bearer.trim().as_bytes());
    let st = load_pairing(state_dir);
    let dev = st
        .devices
        .into_iter()
        .find(|d| !d.revoked && constant_time_str_eq(&d.token_sha256, &hash))?;
    let now_ts = Utc::now().timestamp();
    if method != "GET" {
        // Mutating remote requests MUST supply both HMAC signature AND fresh ±60s timestamp
        // (no legacy timeless HMAC downgrade allowed; prevents post-cache-expiry replay!).
        let sig = signature_hdr?;
        let ts_raw = timestamp_hdr?;
        let ts: i64 = ts_raw.trim().parse().ok()?;
        if (now_ts - ts).abs() > 60 {
            return None;
        }
        let sig_low = sig.trim().to_ascii_lowercase();
        let expected =
            sign_remote_request_with_timestamp(&dev.signing_secret_hex, method, path, body, ts);
        if !constant_time_str_eq(&sig_low, &expected) {
            return None;
        }
        if !check_and_record_remote_replay(&dev.device_id, &sig_low, now_ts) {
            return None;
        }
        return Some(dev);
    }
    if let Some(sig) = signature_hdr {
        let sig_low = sig.trim().to_ascii_lowercase();
        if let Some(ts_raw) = timestamp_hdr {
            let ts: i64 = ts_raw.trim().parse().ok()?;
            if (now_ts - ts).abs() > 60 {
                return None;
            }
            let expected =
                sign_remote_request_with_timestamp(&dev.signing_secret_hex, method, path, body, ts);
            if !constant_time_str_eq(&sig_low, &expected) {
                return None;
            }
        } else {
            let expected = sign_remote_request(&dev.signing_secret_hex, method, path, body);
            if !constant_time_str_eq(&sig_low, &expected) {
                return None;
            }
        }
    }
    Some(dev)
}

// ============================================================================
// Pure-Rust Loopback HTTP/1.1 Server
// ============================================================================

/// Starts the Local Unified API & MCP Gateway on `bind_addr` (default `127.0.0.1:17830`).
pub async fn start_local_gateway(
    orch: Arc<FocusOrchestrator>,
    bind_addr: &str,
) -> Result<GatewayHandle> {
    let listener = TcpListener::bind(bind_addr).await?;
    let addr = listener.local_addr()?;
    let (tx, mut rx) = oneshot::channel::<()>();

    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = &mut rx => {
                    break;
                }
                accepted = listener.accept() => {
                    if let Ok((stream, _peer)) = accepted {
                        let o = orch.clone();
                        tokio::spawn(async move {
                            let _ = handle_connection(stream, o).await;
                        });
                    }
                }
            }
        }
    });

    Ok(GatewayHandle {
        addr,
        shutdown_tx: Some(tx),
    })
}

struct ParsedHttp {
    method: String,
    path: String,
    headers: HashMap<String, String>,
    body: String,
}

const MAX_GATEWAY_BODY_BYTES: usize = 512 * 1024;

enum ReadHttpResult {
    Ok(ParsedHttp),
    BadRequest(String),
    TooLarge,
    ClosedOrInvalid,
}

async fn read_chunked_body(
    stream: &mut TcpStream,
    initial: &[u8],
    max_bytes: usize,
) -> std::result::Result<Vec<u8>, ReadHttpResult> {
    let mut raw = initial.to_vec();
    let mut decoded = Vec::new();
    let mut pos = 0usize;
    let mut tmp = [0u8; 2048];

    loop {
        // Ensure chunk size line ending with CRLF
        let line_end = loop {
            if let Some(rel) = raw[pos..].windows(2).position(|w| w == b"\r\n") {
                break pos + rel;
            }
            if raw.len() - pos > 128 {
                return Err(ReadHttpResult::BadRequest("非法 chunked 块头".into()));
            }
            match stream.read(&mut tmp).await {
                Ok(0) | Err(_) => {
                    return Err(ReadHttpResult::BadRequest("chunked 请求体不完整".into()));
                }
                Ok(n) => raw.extend_from_slice(&tmp[..n]),
            }
        };
        let size_line = std::str::from_utf8(&raw[pos..line_end])
            .map_err(|_| ReadHttpResult::BadRequest("非法 chunked 块长度编码".into()))?
            .split(';')
            .next()
            .unwrap_or("")
            .trim();
        let chunk_size = usize::from_str_radix(size_line, 16)
            .map_err(|_| ReadHttpResult::BadRequest("非法 chunked 十六进制长度".into()))?;
        pos = line_end + 2;

        if chunk_size == 0 {
            return Ok(decoded);
        }
        if decoded.len().saturating_add(chunk_size) > max_bytes {
            return Err(ReadHttpResult::TooLarge);
        }

        let need_end = pos
            .checked_add(chunk_size)
            .and_then(|v| v.checked_add(2))
            .ok_or_else(|| ReadHttpResult::BadRequest("chunked 长度溢出".into()))?;
        while raw.len() < need_end {
            match stream.read(&mut tmp).await {
                Ok(0) | Err(_) => {
                    return Err(ReadHttpResult::BadRequest("chunked 请求体半包截断".into()));
                }
                Ok(n) => raw.extend_from_slice(&tmp[..n]),
            }
        }
        if &raw[pos + chunk_size..pos + chunk_size + 2] != b"\r\n" {
            return Err(ReadHttpResult::BadRequest("chunked 块结尾缺少 CRLF".into()));
        }
        decoded.extend_from_slice(&raw[pos..pos + chunk_size]);
        pos = need_end;
    }
}

async fn read_http_request(stream: &mut TcpStream) -> ReadHttpResult {
    let mut buf = Vec::with_capacity(4096);
    let mut tmp = [0u8; 2048];
    let header_end = loop {
        let n = match stream.read(&mut tmp).await {
            Ok(0) | Err(_) => return ReadHttpResult::ClosedOrInvalid,
            Ok(n) => n,
        };
        buf.extend_from_slice(&tmp[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos + 4;
        }
        if buf.len() > 65_536 {
            return ReadHttpResult::TooLarge;
        }
    };

    let head_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head_str.split("\r\n");
    let Some(first) = lines.next() else {
        return ReadHttpResult::ClosedOrInvalid;
    };
    let mut parts = first.split_whitespace();
    let Some(method_raw) = parts.next() else {
        return ReadHttpResult::ClosedOrInvalid;
    };
    let Some(raw_target) = parts.next() else {
        return ReadHttpResult::ClosedOrInvalid;
    };
    let method = method_raw.to_ascii_uppercase();
    let path = raw_target.split('?').next().unwrap_or(raw_target).to_string();

    let mut headers = HashMap::new();
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }

    let body_bytes = if let Some(te) = headers.get("transfer-encoding") {
        let te_low = te.to_ascii_lowercase();
        if te_low.split(',').any(|p| p.trim() == "chunked") {
            match read_chunked_body(stream, &buf[header_end..], MAX_GATEWAY_BODY_BYTES).await {
                Ok(b) => b,
                Err(err_res) => return err_res,
            }
        } else {
            return ReadHttpResult::BadRequest(format!("不支持的 Transfer-Encoding: {}", te));
        }
    } else if let Some(cl_raw) = headers.get("content-length") {
        let Ok(content_len) = cl_raw.trim().parse::<usize>() else {
            return ReadHttpResult::BadRequest("非法的 Content-Length 请求头".into());
        };
        if content_len > MAX_GATEWAY_BODY_BYTES {
            return ReadHttpResult::TooLarge;
        }
        let mut body_bytes = buf[header_end..].to_vec();
        while body_bytes.len() < content_len {
            let n = match stream.read(&mut tmp).await {
                Ok(0) | Err(_) => {
                    return ReadHttpResult::BadRequest("请求体不完整（Content-Length 半包截断）".into());
                }
                Ok(n) => n,
            };
            body_bytes.extend_from_slice(&tmp[..n]);
        }
        body_bytes.truncate(content_len);
        body_bytes
    } else {
        Vec::new()
    };

    ReadHttpResult::Ok(ParsedHttp {
        method,
        path,
        headers,
        body: String::from_utf8_lossy(&body_bytes).to_string(),
    })
}

async fn write_empty_response(stream: &mut TcpStream, status: u16, reason: &str) {
    let resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Length: 0\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n",
        status, reason
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn write_json_response(stream: &mut TcpStream, status: u16, reason: &str, payload: &Value) {
    let body = serde_json::to_string(payload).unwrap_or_else(|_| "{}".into());
    let resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'\r\nConnection: close\r\n\r\n{}",
        status,
        reason,
        body.len(),
        body
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

async fn write_html_response(stream: &mut TcpStream, html: &str) {
    let resp = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nX-Frame-Options: DENY\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'self' 'unsafe-inline'\r\nConnection: close\r\n\r\n{}",
        html.len(),
        html
    );
    let _ = stream.write_all(resp.as_bytes()).await;
    let _ = stream.shutdown().await;
}

/// Zero-dependency <9KB Pure-Rust Embedded Mobile Remote Approval PWA (works over LAN / Tailscale).
const MOBILE_APPROVAL_PWA_HTML: &str = r##"<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1"><title>XyzCode 手机拍板台</title><style>
:root{--bg:#0b0f15;--card:#141b25;--bd:#263244;--fg:#f1f5f9;--mu:#94a3b8;--ac:#14b8a6;--ok:#10b981;--warn:#f59e0b}
@media(prefers-color-scheme:light){:root{--bg:#f4f7fa;--card:#fff;--bd:#e2e8f0;--fg:#0f172a;--mu:#475569;--ac:#0d9488}}
*{box-sizing:border-box}body{margin:0;padding:14px;font-family:-apple-system,BlinkMacSystemFont,"Segoe UI",sans-serif;background:var(--bg);color:var(--fg)}
.top{display:flex;align-items:center;justify-content:space-between;margin-bottom:12px}.brand{font-weight:700;font-size:18px;letter-spacing:-.2px}
.pill{font-size:11px;padding:3px 9px;border-radius:99px;background:rgba(20,184,166,.16);color:var(--ac);font-weight:600}
.card{background:var(--card);border:1px solid var(--bd);border-radius:14px;padding:14px;margin-bottom:12px}
.title{font-weight:650;font-size:15px;margin:0 0 6px}.sub{font-size:12px;color:var(--mu);line-height:1.5;white-space:pre-wrap}
.row{display:flex;gap:8px;flex-wrap:wrap;margin-top:10px}
button{border:1px solid var(--bd);background:var(--card);color:var(--fg);padding:9px 13px;border-radius:10px;font-size:13px;font-weight:600;cursor:pointer}
button.pri{background:var(--ac);color:#041514;border-color:var(--ac)}button.warn{border-color:var(--warn);color:var(--warn)}
input{width:100%;padding:10px 12px;border-radius:10px;border:1px solid var(--bd);background:var(--bg);color:var(--fg);font-size:14px;margin-top:6px}
.seg{display:flex;gap:6px;margin-top:8px}.seg button{flex:1;padding:7px 4px;font-size:12px}.seg button.on{background:var(--ac);color:#041514;border-color:var(--ac)}
.muted{font-size:12px;color:var(--mu);text-align:center;margin-top:12px}
</style></head><body>
<div class="top"><div class="brand">🐾 XyzCode 远程拍板台</div><span id="st" class="pill">未配对</span></div>
<div id="pairBox" class="card"><div class="title">输入桌面端 6 位配对码</div><div class="sub">在桌面端「安全与网关 → 手机远程拍板」点击生成配对码，全程 HMAC-SHA256 防重放签名。</div>
<input id="code" inputmode="numeric" maxlength="6" placeholder="6 位配对码"><input id="dname" value="我的手机" placeholder="设备名称">
<div class="row"><button class="pri" onclick="claim()">立即配对连接</button></div><div id="perr" class="sub" style="color:#f43f5e;margin-top:6px"></div></div>
<div id="app" style="display:none">
<div class="card"><div class="title" id="petTitle">🐾 宠物 SQLite 管家</div><div class="sub" id="relay"></div>
<div class="seg"><button id="m_advisor" onclick="setMode('advisor')">Lv.1 参谋</button><button id="m_green_auto" onclick="setMode('green_auto')">Lv.2 绿灯代批</button><button id="m_full_autopilot" onclick="setMode('full_autopilot')">Lv.3 全权托管</button></div></div>
<div id="l2List"></div>
<div class="row"><button onclick="refresh()">↻ 刷新状态</button><button onclick="petTap()">🐾 摸摸宠物</button><button onclick="unpair()" style="margin-left:auto">退出配对</button></div>
</div><div id="toast" class="muted"></div>
<script>
const K='xyz_rem_v1';const enc=new TextEncoder();
function hex(b){return Array.from(new Uint8Array(b)).map(x=>x.toString(16).padStart(2,'0')).join('');}
async function signReq(sec,ts,m,p,body){const k=await crypto.subtle.importKey('raw',enc.encode(sec),{name:'HMAC',hash:'SHA-256'},false,['sign']);const sig=await crypto.subtle.sign('HMAC',k,enc.encode(ts+'\n'+m+'\n'+p+'\n'+body));return hex(sig);}
async function rfetch(m,p,obj){const s=JSON.parse(localStorage.getItem(K)||'null');if(!s)throw '未配对';const body=obj?JSON.stringify(obj):'';const ts=Math.floor(Date.now()/1000);const sig=await signReq(s.secret,ts,m,p,body);const r=await fetch(p,{method:m,headers:{'Authorization':'Bearer '+s.token,'X-XyzCode-Timestamp':String(ts),'X-XyzCode-Signature':sig,'Content-Type':'application/json'},body:obj?body:undefined});return r.json();}
function msg(t){document.getElementById('toast').textContent=t;}
async function claim(){const code=document.getElementById('code').value.trim();const dname=document.getElementById('dname').value.trim()||'手机';const r=await fetch('/remote/pair/claim',{method:'POST',headers:{'Content-Type':'application/json'},body:JSON.stringify({code,device_name:dname})});const j=await r.json();if(!j.ok){document.getElementById('perr').textContent=j.error||'配对失败';return;}localStorage.setItem(K,JSON.stringify({token:j.remote_token,secret:j.signing_secret_hex,name:j.device_name}));boot();}
async function decide(id,ok){const note=ok?'手机端拍板放行':(prompt('打回原因（宠物会自动学习为你的红线）：')||'手机端要求返工');const j=await rfetch('POST','/remote/outbox/'+id+'/decide',{approve:ok,note});msg(j.message||'已处理');refresh();}
async function setMode(mode){const j=await rfetch('POST','/remote/pet/mode',{mode});msg(j.message||'已切换');refresh();}
async function petTap(){const j=await rfetch('POST','/remote/pet/interact',{});msg(j.reply||'🐾');}
function unpair(){localStorage.removeItem(K);location.reload();}
async function refresh(){try{const j=await rfetch('GET','/remote/snapshot');if(!j.ok){msg('连接失效，请重新配对');return;}document.getElementById('st').textContent=(j.busy?'运行中 · ':'就绪 · ')+(j.pending_l2||[]).length+' 待拍板';document.getElementById('petTitle').textContent='🐾 '+(j.pet?j.pet.name:'宠物')+' · '+(j.pet?j.pet.stage:'')+' ('+(j.pet?j.pet.xp:0)+' XP)';document.getElementById('relay').textContent=j.pet_relay||'工作区：'+(j.workspace||'');['advisor','green_auto','full_autopilot'].forEach(m=>{document.getElementById('m_'+m).className=(j.pet_delegation===m?'on':'');});const box=document.getElementById('l2List');const items=j.pending_l2||[];if(!items.length){box.innerHTML='<div class="card"><div class="title">✓ 当前零待拍板</div><div class="sub">常驻管家后台推进中，有 L2 交付会第一时间汇入这里。</div></div>';}else{box.innerHTML=items.map(it=>'<div class="card"><div class="title">'+it.title.replace(/</g,'&lt;')+'</div><div class="sub">'+it.summary.replace(/</g,'&lt;')+'</div><div class="row"><button class="pri" onclick="decide(\''+it.id+'\',true)">✓ 拍板放行</button><button class="warn" onclick="decide(\''+it.id+'\',false)">↺ 打回返工</button></div></div>').join('');}}catch(e){msg('刷新失败: '+e);}}
function boot(){const s=localStorage.getItem(K);const q=new URLSearchParams(location.search).get('code');if(q&&!s){document.getElementById('code').value=q;}if(s){document.getElementById('pairBox').style.display='none';document.getElementById('app').style.display='block';refresh();}}
boot();setInterval(()=>{if(localStorage.getItem(K))refresh();},6000);
</script></body></html>"##;

/// Strictly validates loopback `Host` headers against DNS-rebinding attacks
/// (rejects tricks like `localhost.evil.com` or `127.0.0.1.evil.com`).
pub fn is_local_host_header(host: &str) -> bool {
    let h = host.trim().to_ascii_lowercase();
    if h.is_empty() {
        return false;
    }
    if let Some(rest) = h.strip_prefix("[::1]") {
        return rest.is_empty()
            || rest
                .strip_prefix(':')
                .map(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
                .unwrap_or(false);
    }
    let (name, port_ok) = match h.split_once(':') {
        Some((n, p)) => (n, !p.is_empty() && p.chars().all(|c| c.is_ascii_digit())),
        None => (h.as_str(), true),
    };
    port_ok && matches!(name, "127.0.0.1" | "localhost")
}

fn extract_bearer(headers: &HashMap<String, String>) -> Option<String> {
    let raw = headers.get("authorization")?;
    raw.strip_prefix("Bearer ")
        .or_else(|| raw.strip_prefix("bearer "))
        .map(|s| s.trim().to_string())
}

async fn handle_connection(mut stream: TcpStream, orch: Arc<FocusOrchestrator>) -> Result<()> {
    let req = match tokio::time::timeout(
        std::time::Duration::from_secs(10),
        read_http_request(&mut stream),
    )
    .await
    {
        Ok(ReadHttpResult::Ok(r)) => r,
        Ok(ReadHttpResult::BadRequest(msg)) => {
            write_json_response(
                &mut stream,
                400,
                "Bad Request",
                &json!({ "error": "bad_request", "message": msg }),
            )
            .await;
            return Ok(());
        }
        Ok(ReadHttpResult::TooLarge) => {
            write_json_response(
                &mut stream,
                413,
                "Payload Too Large",
                &json!({ "error": "payload_too_large", "message": "请求体超过本地网关 512KB 上限" }),
            )
            .await;
            return Ok(());
        }
        Ok(ReadHttpResult::ClosedOrInvalid) | Err(_) => return Ok(()),
    };

    let is_remote_route = req.path.starts_with("/remote/") || req.path == "/mobile" || req.path.starts_with("/mobile?");
    // Strict CSRF Hardening: reject cross-site `Origin` everywhere; allow same-origin ONLY on `/remote/*` for the built-in `/mobile` PWA!
    if let Some(origin) = req.headers.get("origin") {
        let host_hdr = req.headers.get("host").map(|s| s.trim()).unwrap_or("");
        let same_origin = is_remote_route
            && !host_hdr.is_empty()
            && (origin.eq_ignore_ascii_case(&format!("http://{}", host_hdr))
                || origin.eq_ignore_ascii_case(&format!("https://{}", host_hdr)));
        if !same_origin {
            write_json_response(
                &mut stream,
                403,
                "Forbidden",
                &json!({ "error": "origin_forbidden", "message": "XyzCode 本地网关拒绝携带 Origin 头的跨站请求" }),
            )
            .await;
            return Ok(());
        }
    }

    if !is_remote_route {
        let host_ok = req
            .headers
            .get("host")
            .map(|h| h.trim())
            .filter(|h| !h.is_empty())
            .map(is_local_host_header)
            .unwrap_or(false);
        if !host_ok {
            write_json_response(
                &mut stream,
                403,
                "Forbidden",
                &json!({ "error": "host_forbidden", "message": "本地网关仅接受非空回环 Host (127.0.0.1 / localhost)" }),
            )
            .await;
            return Ok(());
        }
    }

    // 1. Public loopback health probe
    if req.method == "GET" && req.path == "/v1/health" {
        write_json_response(
            &mut stream,
            200,
            "OK",
            &json!({ "ok": true, "app": "XyzCode", "protocol": "v1+mcp+remote" }),
        )
        .await;
        return Ok(());
    }

    // 1b. Pure-Rust Embedded Mobile Remote Approval PWA (`GET /mobile`)
    if req.method == "GET" && (req.path == "/mobile" || req.path.starts_with("/mobile?")) {
        write_html_response(&mut stream, MOBILE_APPROVAL_PWA_HTML).await;
        return Ok(());
    }

    // 2. P2 Remote Pairing Claim (no prior token, requires valid 6-digit one-time code)
    if req.method == "POST" && req.path == "/remote/pair/claim" {
        let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
        let code = parsed.get("code").and_then(|v| v.as_str()).unwrap_or("");
        let name = parsed
            .get("device_name")
            .and_then(|v| v.as_str())
            .unwrap_or("远端设备");
        match claim_remote_pairing_code(&orch.state_dir, code, name) {
            Ok((dev, token)) => {
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({
                        "ok": true,
                        "device_id": dev.device_id,
                        "device_name": dev.device_name,
                        "remote_token": token,
                        "signing_secret_hex": dev.signing_secret_hex,
                    }),
                )
                .await;
            }
            Err(e) => {
                write_json_response(
                    &mut stream,
                    401,
                    "Unauthorized",
                    &json!({ "ok": false, "error": e.to_string() }),
                )
                .await;
            }
        }
        return Ok(());
    }

    // 3. P2 Authenticated Remote Bridge routes (`/remote/*`)
    if is_remote_route {
        let Some(bearer) = extract_bearer(&req.headers) else {
            write_json_response(
                &mut stream,
                401,
                "Unauthorized",
                &json!({ "error": "missing_remote_token" }),
            )
            .await;
            return Ok(());
        };
        let sig = req.headers.get("x-xyzcode-signature").map(|s| s.as_str());
        let ts_hdr = req.headers.get("x-xyzcode-timestamp").map(|s| s.as_str());
        let Some(dev) = verify_remote_device(
            &orch.state_dir,
            &bearer,
            sig,
            ts_hdr,
            &req.method,
            &req.path,
            &req.body,
        ) else {
            write_json_response(
                &mut stream,
                401,
                "Unauthorized",
                &json!({ "error": "invalid_remote_signature_or_token" }),
            )
            .await;
            return Ok(());
        };

        if req.method == "GET" && req.path == "/remote/status" {
            let pending = orch.store.list_outbox(true);
            let comp = orch.companion_state();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "ok": true,
                    "device": dev.device_name,
                    "pending_l2_count": pending.len(),
                    "pending_l2": pending.iter().map(|o| json!({
                        "id": o.id, "title": o.title, "summary": o.summary, "level": format!("{:?}", o.level)
                    })).collect::<Vec<_>>(),
                    "pet": { "name": comp.nickname, "stage": comp.stage().label(), "xp": comp.xp },
                    "busy": orch.coordinator_busy.load(Ordering::SeqCst),
                }),
            )
            .await;
            return Ok(());
        }

        // XyzCode robustness defense: full-state snapshot resync endpoint so mobile/remote clients
        // always recover cleanly after disconnect without `replayGraceExceeded` dead-ends!
        if req.method == "GET" && req.path == "/remote/snapshot" {
            let pending = orch.store.list_outbox(true);
            let tasks = orch.store.list_tasks();
            let recent_msgs = orch
                .store
                .list_messages(crate::types::COORDINATOR_SESSION_ID, true, 12);
            let comp = orch.companion_state();
            let roi = orch.compute_roi();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "ok": true,
                    "snapshot_version": Utc::now().timestamp_millis(),
                    "device": dev.device_name,
                    "workspace": orch.workspace_dir().to_string_lossy(),
                    "mode": format!("{:?}", orch.mode()),
                    "role_mode": orch.active_role_mode().id,
                    "busy": orch.coordinator_busy.load(Ordering::SeqCst),
                    "active_workers": tasks.iter().filter(|t| t.status.is_active()).count(),
                    "tasks": tasks.iter().take(8).map(|t| json!({
                        "id": t.id, "title": t.title, "status": t.status.as_str(), "model": t.routed_model, "tau": t.token_ledger.weighted_tau
                    })).collect::<Vec<_>>(),
                    "pending_l2": pending.iter().map(|o| json!({
                        "id": o.id, "title": o.title, "summary": o.summary
                    })).collect::<Vec<_>>(),
                    "recent_messages": recent_msgs.iter().map(|m| json!({
                        "turn": m.turn, "role": m.role, "content": m.content.chars().take(280).collect::<String>()
                    })).collect::<Vec<_>>(),
                    "pet": { "name": comp.display_name(), "stage": comp.stage().label(), "xp": comp.xp },
                    "pet_delegation": orch.pet_delegation_mode().id(),
                    "pet_relay": orch.pet_session_relay_brief().relay_summary_line,
                    "roi": { "first_pass_pct": roi.first_pass_rate_pct, "avg_tau": roi.avg_tau_per_accepted }
                }),
            )
            .await;
            return Ok(());
        }

        if req.method == "POST"
            && req.path.starts_with("/remote/outbox/")
            && req.path.ends_with("/decide")
        {
            let id = req
                .path
                .trim_start_matches("/remote/outbox/")
                .trim_end_matches("/decide");
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let approve = parsed
                .get("approve")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let note = parsed.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let decision = if approve { "approve" } else { "rework" };
            let id_owned = id.to_string();
            let decision_owned = decision.to_string();
            let note_owned = note.to_string();
            let orch_c = Arc::clone(&orch);
            let (exists, msg) = tokio::task::spawn_blocking(move || {
                let exists = orch_c.store.get_outbox(&id_owned).is_some();
                let msg = if exists {
                    orch_c
                        .act_outbox(&id_owned, &decision_owned, &note_owned)
                        .unwrap_or_else(|e| e.to_string())
                } else {
                    "未找到拍板卡片".into()
                };
                (exists, msg)
            })
            .await
            .unwrap_or_else(|e| (false, format!("执行拍板任务异常: {}", e)));
            write_json_response(
                &mut stream,
                if exists { 200 } else { 404 },
                if exists { "OK" } else { "Not Found" },
                &json!({ "ok": exists, "id": id, "approved": approve, "by": dev.device_name, "message": msg }),
            )
            .await;
            return Ok(());
        }

        if req.method == "POST" && req.path == "/remote/pet/interact" {
            let line = orch.pet_companion();
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "ok": true, "reply": line }),
            )
            .await;
            return Ok(());
        }

        if req.method == "POST" && req.path == "/remote/pet/mode" {
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let mode_str = parsed.get("mode").and_then(|v| v.as_str()).unwrap_or("advisor");
            let mode = crate::pet_brain::PetDelegationMode::from_id(mode_str);
            let _ = orch.set_pet_delegation_mode(mode);
            let mut swept = 0usize;
            if mode != crate::pet_brain::PetDelegationMode::Advisor {
                let orch_c = Arc::clone(&orch);
                swept = tokio::task::spawn_blocking(move || orch_c.pet_sweep_unread_l2().len())
                    .await
                    .unwrap_or(0);
            }
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "ok": true,
                    "mode": mode.id(),
                    "swept": swept,
                    "message": format!("🐾 已切换为「{}」{}", mode.short_label(), if swept > 0 { format!("（自动代批 {} 项）", swept) } else { String::new() })
                }),
            )
            .await;
            return Ok(());
        }

        write_json_response(&mut stream, 404, "Not Found", &json!({ "error": "not_found" })).await;
        return Ok(());
    }

    // 4. All `/v1/*`, `/mcp`, `/compat/*` endpoints require a valid Scoped Bearer Token
    let Some(bearer) = extract_bearer(&req.headers) else {
        write_json_response(
            &mut stream,
            401,
            "Unauthorized",
            &json!({ "error": "missing_bearer_token", "message": "请在 Authorization: Bearer <token> 携带有效令牌" }),
        )
        .await;
        return Ok(());
    };

    let allowed_scopes: &[&str] = if req.path.starts_with("/v1/outbox/") && req.path.ends_with("/decide") {
        &["approval"]
    } else if req.path == "/v1/outbox" {
        &["approval", "read"]
    } else if req.path == "/v1/steer" || req.path == "/compat/openai/v1/chat/completions" {
        &["chat"]
    } else if req.path == "/v1/events" {
        &["chat", "events"]
    } else if req.path == "/v1/bank" {
        &["bank", "read"]
    } else if req.path == "/v1/oracle" {
        &["oracle", "read"]
    } else if req.path == "/mcp" || req.path.starts_with("/mcp/") {
        allowed_scopes_for_mcp_body(&req.body)
    } else {
        &["read"]
    };

    let Some(tok) = verify_bearer_token_any(&orch.state_dir, &bearer, allowed_scopes) else {
        let primary_required = allowed_scopes.first().copied().unwrap_or("read");
        write_json_response(
            &mut stream,
            403,
            "Forbidden",
            &json!({
                "error": "invalid_or_insufficient_scope",
                "required_scope": primary_required,
                "allowed_scopes": allowed_scopes
            }),
        )
        .await;
        return Ok(());
    };

    // Route dispatch
    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/v1/status") => {
            let comp = orch.companion_state();
            let tasks = orch.store.list_tasks();
            let outbox = orch.store.list_outbox(true);
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "ok": true,
                    "app": "XyzCode",
                    "workspace": orch.workspace_dir().to_string_lossy(),
                    "busy": orch.coordinator_busy.load(Ordering::SeqCst),
                    "pending_steers": orch.pending_steer_count(),
                    "tasks_total": tasks.len(),
                    "pending_l2": outbox.len(),
                    "pet": { "name": comp.nickname, "stage": comp.stage().label(), "xp": comp.xp },
                    "token_label": tok.label,
                }),
            )
            .await;
        }
        ("GET", "/v1/bank") => {
            let entries = orch.store.list_bank_entries();
            write_json_response(&mut stream, 200, "OK", &json!({ "ok": true, "entries": entries }))
                .await;
        }
        ("GET", "/v1/oracle") => {
            let cal = orch.oracle_calibration();
            let moves = orch.list_speculative_moves(None);
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({ "ok": true, "calibration": cal, "speculative_moves": moves }),
            )
            .await;
        }
        ("GET", "/v1/outbox") => {
            let items = orch.store.list_outbox(true);
            write_json_response(&mut stream, 200, "OK", &json!({ "ok": true, "items": items }))
                .await;
        }
        ("POST", "/v1/steer") => {
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let msg = parsed.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
            if msg.is_empty() {
                write_json_response(&mut stream, 400, "Bad Request", &json!({ "error": "empty_message" })).await;
            } else {
                let queued = orch.push_steer(msg);
                write_json_response(
                    &mut stream,
                    200,
                    "OK",
                    &json!({ "ok": true, "queued_steers": queued }),
                )
                .await;
            }
        }
        ("POST", "/v1/events") => {
            // Strictly tagged ExternalUntrusted — recorded in transient event inbox, NEVER enters permanent memory!
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let src = parsed
                .get("source")
                .and_then(|v| v.as_str())
                .unwrap_or("api_webhook");
            let summary = parsed
                .get("summary")
                .and_then(|v| v.as_str())
                .unwrap_or(&req.body);
            let trust = InputTrustSource::ExternalUntrusted(src.to_string());
            let evt = orch.ingest_external_event(src, summary, trust);
            write_json_response(
                &mut stream,
                202,
                "Accepted",
                &json!({
                    "ok": true,
                    "event": evt,
                    "memory_write_allowed": false,
                }),
            )
            .await;
        }
        ("POST", p) if p == "/mcp" || p.starts_with("/mcp/") => {
            // Streamable HTTP MCP standard: JSON-RPC notifications (no `id`) return HTTP 202 Accepted!
            if let Ok(v) = serde_json::from_str::<Value>(&req.body) {
                let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
                if v.get("id").is_none()
                    && (method == "notifications/initialized" || method.starts_with("notifications/"))
                {
                    write_empty_response(&mut stream, 202, "Accepted").await;
                    return Ok(());
                }
            }
            let bank_override = p
                .strip_prefix("/mcp/")
                .map(|s| s.trim_matches('/').to_string())
                .filter(|s| !s.is_empty());
            let orch_c = Arc::clone(&orch);
            let body_owned = req.body.clone();
            let resp = tokio::task::spawn_blocking(move || {
                handle_mcp_jsonrpc(&orch_c, &body_owned, bank_override.as_deref())
            })
            .await
            .unwrap_or_else(|e| {
                json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32603, "message": format!("Internal error: {}", e) }
                })
            });
            write_json_response(&mut stream, 200, "OK", &resp).await;
        }
        ("GET", "/compat/openai/v1/models") => {
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "object": "list",
                    "data": [{ "id": "xyzcode-coordinator", "object": "model", "owned_by": "xyzcode" }]
                }),
            )
            .await;
        }
        ("POST", "/compat/openai/v1/chat/completions") => {
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let prompt = parsed
                .get("messages")
                .and_then(|m| m.as_array())
                .and_then(|arr| arr.last())
                .and_then(|m| m.get("content"))
                .and_then(|c| c.as_str())
                .unwrap_or("")
                .trim();
            let reply = orch.ask_side_question_sync_fallback(prompt).await;
            write_json_response(
                &mut stream,
                200,
                "OK",
                &json!({
                    "id": format!("chatcmpl-{}", &Uuid::new_v4().simple().to_string()[..10]),
                    "object": "chat.completion",
                    "model": "xyzcode-coordinator",
                    "choices": [{
                        "index": 0,
                        "message": { "role": "assistant", "content": reply },
                        "finish_reason": "stop"
                    }]
                }),
            )
            .await;
        }
        ("POST", p) if p.starts_with("/v1/outbox/") && p.ends_with("/decide") => {
            let id = p
                .trim_start_matches("/v1/outbox/")
                .trim_end_matches("/decide");
            let parsed: Value = serde_json::from_str(&req.body).unwrap_or(Value::Null);
            let approve = parsed
                .get("approve")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let note = parsed.get("note").and_then(|v| v.as_str()).unwrap_or("");
            let decision = if approve { "approve" } else { "rework" };
            let id_owned = id.to_string();
            let decision_owned = decision.to_string();
            let note_owned = note.to_string();
            let orch_c = Arc::clone(&orch);
            let (exists, msg) = tokio::task::spawn_blocking(move || {
                let exists = orch_c.store.get_outbox(&id_owned).is_some();
                let msg = if exists {
                    orch_c
                        .act_outbox(&id_owned, &decision_owned, &note_owned)
                        .unwrap_or_else(|e| e.to_string())
                } else {
                    "未找到拍板卡片".into()
                };
                (exists, msg)
            })
            .await
            .unwrap_or_else(|e| (false, format!("执行拍板任务异常: {}", e)));
            write_json_response(
                &mut stream,
                if exists { 200 } else { 404 },
                if exists { "OK" } else { "Not Found" },
                &json!({ "ok": exists, "id": id, "approved": approve, "message": msg }),
            )
            .await;
        }
        _ => {
            write_json_response(
                &mut stream,
                404,
                "Not Found",
                &json!({ "error": "endpoint_not_found", "path": req.path }),
            )
            .await;
        }
    }

    Ok(())
}

/// JSON-RPC 2.0 Streamable HTTP MCP endpoint (`/mcp` and per-bank `/mcp/{bank_id}/`).
/// Exposes XyzCode as a 100% Pure-Rust Zero-Docker Local Epistemic Memory Brain for
/// any standard Streamable HTTP MCP client!
pub fn handle_mcp_jsonrpc(
    orch: &FocusOrchestrator,
    body: &str,
    bank_override: Option<&str>,
) -> Value {
    let Ok(req) = serde_json::from_str::<Value>(body) else {
        return json!({
            "jsonrpc": "2.0",
            "id": null,
            "error": { "code": -32700, "message": "Parse error: invalid JSON" }
        });
    };
    let id = req.get("id").cloned().unwrap_or(json!(1));
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or(Value::Null);

    let bank_meta = bank_override
        .and_then(|bid| orch.store.get_memory_bank(bid))
        .unwrap_or_else(|| orch.ensure_active_memory_bank());
    let target_bank_id = bank_override
        .map(str::to_string)
        .unwrap_or_else(|| bank_meta.bank_id.clone());
    let is_read_only = bank_meta.read_only;

    match method {
        "ping" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "notifications/initialized" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {}
        }),
        "initialize" => json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {
                "protocolVersion": "2024-11-05",
                "serverInfo": {
                    "name": "xyzcode-local-mcp",
                    "version": env!("CARGO_PKG_VERSION")
                },
                "capabilities": { "tools": {} },
                "instructions": bank_meta.mcp_instructions
            }
        }),
        "tools/list" => {
            let mut tools = vec![
                json!({
                    "name": "xyzcode_status",
                    "description": "获取 XyzCode 工作台状态、任务数、待拍板卡数与桌宠状态。",
                    "inputSchema": { "type": "object", "properties": {} }
                }),
                json!({
                    "name": "xyzcode_bank_search",
                    "description": "检索 XyzCode 上下文银行条目。",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "query": { "type": "string" } }
                    }
                }),
                json!({
                    "name": "xyzcode_oracle_status",
                    "description": "查询预言机校准系数与当前预判先手队列。",
                    "inputSchema": { "type": "object", "properties": {} }
                }),
                json!({
                    "name": "xyzcode_steer",
                    "description": "向运行中的 XyzCode 主控智能体注入一条中途纠偏指令（不中断当前运行）。",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "message": { "type": "string" } },
                        "required": ["message"]
                    }
                }),
                json!({
                    "name": "xyzcode_memory_recall",
                    "description": "4 路并行召回（IDF BM25 + 语义 + 2跳图谱 + 中英时间窗口），返回排名空间 RRF 结果与 X 光追踪。",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "bank_id": { "type": "string" },
                            "limit": { "type": "integer" },
                            "dedup": { "type": "boolean" }
                        },
                        "required": ["query"]
                    }
                }),
                json!({
                    "name": "xyzcode_memory_reflect",
                    "description": "基于当前记忆库 Disposition 人格、硬指令、活体知识页与证据化观察输出综合反思。",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "bank_id": { "type": "string" }
                        },
                        "required": ["query"]
                    }
                }),
                json!({
                    "name": "xyzcode_pages_list",
                    "description": "列出当前记忆库的全部活体知识页（0-LLM 数据库直读）。",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "bank_id": { "type": "string" } }
                    }
                }),
                json!({
                    "name": "xyzcode_pages_read",
                    "description": "按 slug 读取单张活体知识页完整 Markdown（含 YAML Frontmatter）。",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "slug": { "type": "string" },
                            "bank_id": { "type": "string" }
                        },
                        "required": ["slug"]
                    }
                }),
                json!({
                    "name": "xyzcode_pages_search",
                    "description": "按关键词检索活体知识页。",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "query": { "type": "string" },
                            "bank_id": { "type": "string" }
                        },
                        "required": ["query"]
                    }
                }),
                json!({
                    "name": "xyzcode_review_workspace",
                    "description": format!(
                        "运行 XyzCode v{} 纯 Rust 确定性混合审阅：4 档亲和图智能分包、机密路径拦截、L0 静态预筛、全职业保护性一票否决过滤、Token 地板预算与 Before→After 行为影响简报。",
                        env!("CARGO_PKG_VERSION")
                    ),
                    "inputSchema": { "type": "object", "properties": {} }
                }),
                json!({
                    "name": "xyzcode_review_compare",
                    "description": "跨轮审阅四象限对比（New / Persisting / Resolved / NotReviewed），支持返工自动验收。",
                    "inputSchema": { "type": "object", "properties": {} }
                }),
                json!({
                    "name": "xyzcode_github_radar",
                    "description": "获取 XyzCode GitHub 智能防漏雷达最新 7 维分诊结果（P0/P1/P2/静音与球在谁那边判定依据）。",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "bucket": { "type": "string", "description": "可选过滤: p0 | p1 | actionable | all" }
                        }
                    }
                }),
                json!({
                    "name": "xyzcode_cognitive_lens",
                    "description": "查询 XyzCode 思维透镜（9 大经典原理 + 自定义透镜）、个人复利手册与 0-Token 规则消融体检报告。",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "action": { "type": "string", "description": "status | handbook | ablation" }
                        }
                    }
                }),
            ];
            // Read-Only Knowledge Bank write-gate: hide mutating tools from MCP clients automatically!
            if !is_read_only {
                tools.push(json!({
                    "name": "xyzcode_memory_retain",
                    "description": "向 XyzCode 本地认识论记忆库写入一条带 45 规则隐私防线的长期记忆（world/experience/constraint/dead_end/procedural）。",
                    "inputSchema": {
                        "type": "object",
                        "properties": {
                            "content": { "type": "string" },
                            "fact_type": { "type": "string" },
                            "context": { "type": "string" },
                            "bank_id": { "type": "string" },
                            "tags": { "type": "array", "items": { "type": "string" } }
                        },
                        "required": ["content"]
                    }
                }));
                tools.push(json!({
                    "name": "xyzcode_memory_retract",
                    "description": "撤销过时记忆并自动触发 RetractedGrounding 洗净全部关联活体知识页。",
                    "inputSchema": {
                        "type": "object",
                        "properties": { "unit_id": { "type": "string" } },
                        "required": ["unit_id"]
                    }
                }));
            }
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": { "tools": tools }
            })
        }
        "tools/call" => {
            let name = params.get("name").and_then(|v| v.as_str()).unwrap_or("");
            let args = params.get("arguments").cloned().unwrap_or(Value::Null);
            // Per-bank endpoint `/mcp/{bank_id}` locks the effective bank so `args.bank_id` cannot escape!
            let effective_bank = if let Some(locked_bid) = bank_override {
                locked_bid
            } else {
                args.get("bank_id")
                    .and_then(|v| v.as_str())
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or(&target_bank_id)
            };
            let effective_bank_ro = orch
                .store
                .get_memory_bank(effective_bank)
                .map(|b| b.read_only)
                .unwrap_or(is_read_only);

            let text = match name {
                "xyzcode_status" => {
                    let comp = orch.companion_state();
                    json!({
                        "workspace": orch.workspace_dir().to_string_lossy(),
                        "busy": orch.coordinator_busy.load(Ordering::SeqCst),
                        "tasks": orch.store.list_tasks().len(),
                        "pending_l2": orch.store.list_outbox(true).len(),
                        "active_bank": target_bank_id,
                        "dead_end_intercepts": orch.total_dead_end_intercepts.load(Ordering::Relaxed),
                        "pet": comp.nickname,
                        "pet_stage": comp.stage().label(),
                    })
                    .to_string()
                }
                "xyzcode_bank_search" => {
                    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                    let hits = orch.query_bank_ranked(q, 8);
                    serde_json::to_string(&hits).unwrap_or_else(|_| "[]".into())
                }
                "xyzcode_oracle_status" => {
                    json!({
                        "calibration": orch.oracle_calibration(),
                        "moves": orch.list_speculative_moves(None),
                    })
                    .to_string()
                }
                "xyzcode_steer" => {
                    let msg = args.get("message").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if msg.is_empty() {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": "Invalid params: `message` 不能为空" }
                        });
                    }
                    let n = orch.push_steer(msg);
                    json!({ "ok": true, "queued_steers": n }).to_string()
                }
                "xyzcode_memory_retain" => {
                    if effective_bank_ro {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32001, "message": "只读标准知识库禁止写入 (read_only=true)" }
                        });
                    }
                    let content = args.get("content").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if content.is_empty() {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": "Invalid params: `content` 不能为空" }
                        });
                    }
                    let ftype = crate::epistemic_memory::MemoryFactType::parse(
                        args.get("fact_type").and_then(|v| v.as_str()).unwrap_or("world"),
                    );
                    let ctx = args.get("context").and_then(|v| v.as_str()).unwrap_or("mcp_retain");
                    let tags: Vec<String> = args
                        .get("tags")
                        .and_then(|v| v.as_array())
                        .map(|arr| arr.iter().filter_map(|x| x.as_str().map(str::to_string)).collect())
                        .unwrap_or_else(|| vec!["scope:main".into(), "source:mcp".into()]);
                    match orch.epistemic_retain(Some(effective_bank), ftype, content, ctx, tags, None, None, None) {
                        Ok((unit, def, verdict)) => json!({
                            "ok": unit.is_some(),
                            "unit_id": unit.as_ref().map(|u| u.id.as_str()),
                            "defense_hits": def.hit_count,
                            "defense_matched": def.matched_types,
                            "triage": format!("{:?}", verdict),
                        })
                        .to_string(),
                        Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
                    }
                }
                "xyzcode_memory_recall" => {
                    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                    let limit = args
                        .get("limit")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(8)
                        .clamp(1, 50) as usize;
                    let dedup = args.get("dedup").and_then(|v| v.as_bool()).unwrap_or(false);
                    let (units, trace) = orch.epistemic_recall(Some(effective_bank), q, None, limit, dedup);
                    json!({
                        "ok": true,
                        "bank_id": effective_bank,
                        "elapsed_ms": trace.elapsed_ms,
                        "units": units,
                        "trace": trace,
                    })
                    .to_string()
                }
                "xyzcode_memory_reflect" => {
                    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                    let report = orch.epistemic_reflect(Some(effective_bank), q);
                    json!({ "ok": true, "bank_id": effective_bank, "reflection": report }).to_string()
                }
                "xyzcode_memory_retract" => {
                    if effective_bank_ro {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32001, "message": "只读标准知识库禁止撤销 (read_only=true)" }
                        });
                    }
                    let uid = args.get("unit_id").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if uid.is_empty() {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": "Invalid params: `unit_id` 不能为空" }
                        });
                    }
                    match orch.epistemic_retract(uid) {
                        Ok(pages_cleaned) => json!({ "ok": true, "unit_id": uid, "pages_cleaned": pages_cleaned }).to_string(),
                        Err(e) => json!({ "ok": false, "error": e.to_string() }).to_string(),
                    }
                }
                "xyzcode_pages_list" => {
                    let pages = orch.store.list_living_pages(effective_bank);
                    let summary: Vec<Value> = pages
                        .into_iter()
                        .map(|p| json!({ "slug": p.slug, "title": p.title, "type": p.page_type, "version": p.version, "empty": p.content.trim().is_empty() }))
                        .collect();
                    json!({ "ok": true, "bank_id": effective_bank, "pages": summary }).to_string()
                }
                "xyzcode_pages_read" => {
                    let slug = args.get("slug").and_then(|v| v.as_str()).unwrap_or("").trim();
                    if slug.is_empty() {
                        return json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32602, "message": "Invalid params: `slug` 不能为空" }
                        });
                    }
                    match orch.read_living_page_markdown(Some(effective_bank), slug) {
                        Some(md) => md,
                        None => json!({ "ok": false, "error": format!("未找到活体知识页 '{}'", slug) }).to_string(),
                    }
                }
                "xyzcode_pages_search" => {
                    let q = args.get("query").and_then(|v| v.as_str()).unwrap_or("").to_lowercase();
                    let hits: Vec<Value> = orch
                        .store
                        .list_living_pages(effective_bank)
                        .into_iter()
                        .filter(|p| p.title.to_lowercase().contains(&q) || p.content.to_lowercase().contains(&q) || p.slug.contains(&q))
                        .map(|p| json!({ "slug": p.slug, "title": p.title, "excerpt": p.content.chars().take(240).collect::<String>() }))
                        .collect();
                    json!({ "ok": true, "hits": hits }).to_string()
                }
                "xyzcode_review_workspace" => {
                    let snap = orch.run_hybrid_workspace_review();
                    serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into())
                }
                "xyzcode_review_compare" => {
                    match orch.compare_latest_two_reviews() {
                        Some(cmp) => serde_json::to_string(&cmp).unwrap_or_else(|_| "{}".into()),
                        None => json!({ "ok": false, "message": "至少需要两次审阅记录才能进行四象限对比" }).to_string(),
                    }
                }
                "xyzcode_github_radar" => {
                    let bucket = args.get("bucket").and_then(|v| v.as_str()).unwrap_or("actionable");
                    match orch.latest_github_radar_snapshot() {
                        Some(mut snap) => {
                            snap.items.retain(|it| match bucket {
                                "p0" => it.bucket == crate::github_radar::GitHubPriorityBucket::P0Critical,
                                "p1" => it.bucket == crate::github_radar::GitHubPriorityBucket::P1ActionNeeded,
                                "all" => true,
                                _ => matches!(
                                    it.bucket,
                                    crate::github_radar::GitHubPriorityBucket::P0Critical
                                        | crate::github_radar::GitHubPriorityBucket::P1ActionNeeded
                                ),
                            });
                            serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into())
                        }
                        None => json!({
                            "ok": false,
                            "message": "尚未运行 GitHub 防漏雷达同步（可运行 `xyzcode github sync` 或在消息提醒中心点击立即扫描）"
                        })
                        .to_string(),
                    }
                }
                "xyzcode_cognitive_lens" => {
                    let action = args.get("action").and_then(|v| v.as_str()).unwrap_or("status");
                    match action {
                        "handbook" => {
                            let rules = orch.list_compound_rules();
                            crate::cognitive_lens::render_compound_handbook_markdown(&rules)
                        }
                        "ablation" => {
                            let rep = orch.run_rule_ablation_audit();
                            serde_json::to_string(&rep).unwrap_or_else(|_| "{}".into())
                        }
                        _ => {
                            let st = orch.active_cognitive_lenses();
                            let custom = orch.list_custom_lenses();
                            let rules_cnt = orch.list_compound_rules().iter().filter(|r| r.enabled).count();
                            json!({
                                "active": st,
                                "builtin_count": crate::cognitive_lens::builtin_cognitive_lenses().len(),
                                "custom_lenses": custom,
                                "enabled_compound_rules": rules_cnt,
                                "prompt_section": orch.cognitive_lens_prompt_section()
                            })
                            .to_string()
                        }
                    }
                }
                _ => return json!({
                    "jsonrpc": "2.0",
                    "id": id,
                    "error": { "code": -32601, "message": format!("Unknown MCP tool: {}", name) }
                }),
            };
            json!({
                "jsonrpc": "2.0",
                "id": id,
                "result": {
                    "content": [{ "type": "text", "text": text }]
                }
            })
        }
        _ => json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": { "code": -32601, "message": format!("Unsupported MCP method: {}", method) }
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_scoped_token_strictness_mcp_scopes_pairing_lockout_and_replay() {
        let dir = std::env::temp_dir().join(format!("xyz_gw_sec_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();

        // 1. `bank`-only token MUST NOT implicitly satisfy `read`
        let bank_tok = create_scoped_api_token(&dir, "bank-only", vec!["bank".into()]).unwrap();
        assert!(verify_bearer_token(&dir, &bank_tok.plaintext_token, "bank").is_some());
        assert!(verify_bearer_token(&dir, &bank_tok.plaintext_token, "read").is_none());

        // 2. MCP mutating tools require dedicated scopes (not `read`)
        assert_eq!(
            required_scope_for_mcp_body(r#"{"method":"tools/call","params":{"name":"xyzcode_steer"}}"#),
            "chat"
        );
        assert_eq!(
            required_scope_for_mcp_body(r#"{"method":"tools/call","params":{"name":"xyzcode_memory_retain"}}"#),
            "memory_write"
        );
        assert_eq!(
            required_scope_for_mcp_body(r#"{"method":"tools/call","params":{"name":"xyzcode_status"}}"#),
            "read"
        );

        // 3. Pairing ticket auto-invalidates after 5 wrong guesses
        let ticket = generate_remote_pairing_code(&dir).unwrap();
        for _ in 0..5 {
            assert!(claim_remote_pairing_code(&dir, "000000", "attacker").is_err());
        }
        assert!(
            claim_remote_pairing_code(&dir, &ticket.code, "legit").is_err(),
            "ticket must be invalidated after 5 failed guesses"
        );

        // 4. Timestamped HMAC + replay guard
        let ticket2 = generate_remote_pairing_code(&dir).unwrap();
        let (dev, rem_tok) = claim_remote_pairing_code(&dir, &ticket2.code, "phone").unwrap();
        let now_ts = Utc::now().timestamp();
        let stale_ts = now_ts - 120;
        let stale_sig = sign_remote_request_with_timestamp(&dev.signing_secret_hex, "POST", "/remote/pet/interact", "{}", stale_ts);
        assert!(verify_remote_device(&dir, &rem_tok, Some(&stale_sig), Some(&stale_ts.to_string()), "POST", "/remote/pet/interact", "{}").is_none());

        let fresh_sig = sign_remote_request_with_timestamp(&dev.signing_secret_hex, "POST", "/remote/pet/interact", "{}", now_ts);
        assert!(verify_remote_device(&dir, &rem_tok, Some(&fresh_sig), Some(&now_ts.to_string()), "POST", "/remote/pet/interact", "{}").is_some());
        // Exact replay of same POST signature rejected
        assert!(verify_remote_device(&dir, &rem_tok, Some(&fresh_sig), Some(&now_ts.to_string()), "POST", "/remote/pet/interact", "{}").is_none());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
