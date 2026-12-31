use anyhow::{Context, Result, anyhow};
use chrono::Local;
use futures_util::StreamExt;
use clashflow_common::{
    ConnectionRecord, CoreLogEntry, DelayStatus, ProxyGroupInfo, ProxyMode, ProxyNodeInfo,
    badge_color_index, infer_region_code,
};
use serde::{Deserialize, Deserializer};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio_tungstenite::connect_async;

#[derive(Debug, Clone)]
pub struct CoreApi {
    base_url: String,
    ws_base_url: String,
    secret: String,
    client: reqwest::Client,
}

#[derive(Debug, Deserialize)]
struct VersionResp {
    version: String,
}

#[derive(Debug, Deserialize)]
struct ProxiesResp {
    proxies: HashMap<String, RawProxy>,
}

#[derive(Debug, Deserialize)]
struct RawProxy {
    name: String,
    #[serde(rename = "type")]
    proxy_type: String,
    #[serde(default)]
    now: Option<String>,
    #[serde(default)]
    fixed: Option<String>,
    #[serde(default)]
    all: Option<Vec<String>>,
    #[serde(default)]
    history: Vec<DelayHistoryEntry>,
}

#[derive(Debug, Deserialize)]
struct DelayHistoryEntry {
    delay: u32,
}

#[derive(Debug, Deserialize)]
struct DelayResp {
    delay: u32,
}

fn deserialize_null_default_string<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<String>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_null_default_vec<'de, D>(
    deserializer: D,
) -> std::result::Result<Vec<String>, D::Error>
where
    D: Deserializer<'de>,
{
    Ok(Option::<Vec<String>>::deserialize(deserializer)?.unwrap_or_default())
}

fn deserialize_u64_lenient<'de, D>(deserializer: D) -> std::result::Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    let out = match val {
        Some(serde_json::Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_i64().map(|v| v.max(0) as u64))
            .unwrap_or(0),
        Some(serde_json::Value::String(s)) => s.trim().parse::<u64>().unwrap_or(0),
        _ => 0,
    };
    Ok(out)
}

fn deserialize_port_or_string<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let val = Option::<serde_json::Value>::deserialize(deserializer)?;
    let out = match val {
        Some(serde_json::Value::String(s)) => s,
        Some(serde_json::Value::Number(n)) => {
            if n.as_u64() == Some(0) {
                String::new()
            } else {
                n.to_string()
            }
        }
        _ => String::new(),
    };
    Ok(out)
}

#[derive(Debug, Deserialize)]
struct TrafficMsg {
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    up: u64,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    down: u64,
}

#[derive(Debug, Deserialize)]
struct ConnectionsMsg {
    #[serde(default)]
    connections: Option<Vec<RawConnection>>,
}

#[derive(Debug, Deserialize)]
struct RawConnection {
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    id: String,
    #[serde(default)]
    metadata: RawConnMetadata,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    upload: u64,
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    download: u64,
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    start: String,
    #[serde(default, deserialize_with = "deserialize_null_default_vec")]
    chains: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    rule: String,
    #[serde(
        rename = "rulePayload",
        default,
        deserialize_with = "deserialize_null_default_string"
    )]
    rule_payload: String,
}

#[derive(Debug, Default, Deserialize)]
struct RawConnMetadata {
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    network: String,
    #[serde(
        rename = "type",
        default,
        deserialize_with = "deserialize_null_default_string"
    )]
    conn_type: String,
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    host: String,
    #[serde(
        rename = "sniffHost",
        default,
        deserialize_with = "deserialize_null_default_string"
    )]
    sniff_host: String,
    #[serde(
        rename = "destinationIP",
        default,
        deserialize_with = "deserialize_null_default_string"
    )]
    destination_ip: String,
    #[serde(
        rename = "destinationPort",
        default,
        deserialize_with = "deserialize_port_or_string"
    )]
    destination_port: String,
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    process: String,
    #[serde(
        rename = "processPath",
        default,
        deserialize_with = "deserialize_null_default_string"
    )]
    process_path: String,
}

#[derive(Debug, Deserialize)]
struct RawLogMsg {
    #[serde(
        rename = "type",
        default,
        deserialize_with = "deserialize_null_default_string"
    )]
    level: String,
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    payload: String,
}

#[derive(Debug, Deserialize)]
struct MemoryMsg {
    #[serde(default, deserialize_with = "deserialize_u64_lenient")]
    inuse: u64,
}

#[derive(Debug, Deserialize)]
struct DnsQueryResp {
    #[serde(rename = "Answer", default)]
    answer: Vec<DnsAnswerItem>,
}

#[derive(Debug, Deserialize)]
struct DnsAnswerItem {
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    data: String,
    #[serde(rename = "type", default)]
    rr_type: u16,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DnsResultEntry {
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    pub name: String,
    #[serde(default, deserialize_with = "deserialize_null_default_vec")]
    pub ips: Vec<String>,
    #[serde(default, deserialize_with = "deserialize_null_default_string")]
    pub from_server: String,
}

impl CoreApi {
    pub fn new(port: u16, secret: String) -> Result<Self> {
        let client = reqwest::Client::builder()
            .no_proxy()
            .timeout(Duration::from_secs(8))
            .build()?;

        Ok(Self {
            base_url: format!("http://127.0.0.1:{port}"),
            ws_base_url: format!("ws://127.0.0.1:{port}"),
            secret,
            client,
        })
    }

    fn auth_header(&self) -> String {
        format!("Bearer {}", self.secret)
    }

    pub async fn get_version(&self) -> Result<String> {
        let resp: VersionResp = self
            .client
            .get(format!("{}/version", self.base_url))
            .header("Authorization", self.auth_header())
            .send()
            .await?
            .error_for_status()?
            .json()
            .await?;
        Ok(resp.version)
    }

    /// Resolve a domain via the running meow-rs DNS engine (`GET /dns/query?name=...&type=A`).
    pub async fn query_dns(&self, domain: &str) -> Result<Vec<String>> {
        let encoded = urlencoding::encode(domain);
        let resp = self
            .client
            .get(format!("{}/dns/query?name={encoded}&type=A", self.base_url))
            .header("Authorization", self.auth_header())
            .timeout(Duration::from_secs(6))
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(anyhow!("DNS 解析失败 ({status}): {text}"));
        }
        let body: DnsQueryResp = resp.json().await?;
        let ips: Vec<String> = body
            .answer
            .into_iter()
            .filter(|a| !a.data.is_empty() && (a.rr_type == 1 || a.rr_type == 28 || a.rr_type == 0))
            .map(|a| a.data)
            .collect();
        if ips.is_empty() {
            return Err(anyhow!("未返回 IP 解析记录"));
        }
        Ok(ips)
    }

    /// Fetch recent DNS resolution provenance (`GET /dns/results`) showing which upstream answered.
    pub async fn get_dns_results(&self) -> Result<Vec<DnsResultEntry>> {
        let resp = self
            .client
            .get(format!("{}/dns/results", self.base_url))
            .header("Authorization", self.auth_header())
            .timeout(Duration::from_secs(4))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(Vec::new());
        }
        let list: Vec<DnsResultEntry> = resp.json().await.unwrap_or_default();
        Ok(list)
    }

    pub async fn patch_mode(&self, mode: ProxyMode) -> Result<()> {
        let body = serde_json::json!({ "mode": mode.as_mihomo_str() });
        self.client
            .patch(format!("{}/configs", self.base_url))
            .header("Authorization", self.auth_header())
            .json(&body)
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn patch_tun(&self, enable: bool, stack: &str) -> Result<()> {
        let normalized_stack = crate::config::normalize_meow_tun_stack(stack);
        let body = if enable {
            serde_json::json!({
                "tun": {
                    "enable": true,
                    "stack": normalized_stack,
                    "auto-route": true,
                    "dns-hijack": ["any:53", "tcp://any:53"],
                }
            })
        } else {
            serde_json::json!({
                "tun": {
                    "enable": false,
                }
            })
        };
        let resp = self
            .client
            .patch(format!("{}/configs", self.base_url))
            .header("Authorization", self.auth_header())
            .json(&body)
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(anyhow!("切换 TUN 配置失败 ({status}): {text}"));
        }
        Ok(())
    }

    pub async fn reload_config(&self, config_path: &Path) -> Result<()> {
        let body = serde_json::json!({
            "path": config_path.to_string_lossy().to_string()
        });
        let resp = self
            .client
            .put(format!("{}/configs?force=true", self.base_url))
            .header("Authorization", self.auth_header())
            .json(&body)
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(anyhow!("重载 meow-rs 内核配置失败 ({status}): {text}"));
        }
        Ok(())
    }

    pub async fn get_proxies(&self) -> Result<(Vec<ProxyGroupInfo>, HashMap<String, ProxyNodeInfo>)> {
        let resp: ProxiesResp = self
            .client
            .get(format!("{}/proxies", self.base_url))
            .header("Authorization", self.auth_header())
            .send()
            .await
            .context("获取 meow-rs 节点列表失败")?
            .error_for_status()?
            .json()
            .await?;

        let mut groups = Vec::new();
        let mut nodes = HashMap::new();

        // Preserve order from GLOBAL.all if present (Mihomo puts user proxy-groups there in config order)
        let global_order: Vec<String> = resp
            .proxies
            .get("GLOBAL")
            .and_then(|g| g.all.clone())
            .unwrap_or_default();

        for (name, raw) in &resp.proxies {
            let is_group = raw.all.is_some();
            if is_group && name != "GLOBAL" {
                // Mihomo Meta v1.19 supports manual node selection (`PUT /proxies/{group}`)
                // on Selector, URLTest, and Fallback groups (fixing the selected node).
                let selectable = matches!(
                    raw.proxy_type.to_ascii_lowercase().as_str(),
                    "selector" | "urltest" | "fallback"
                );
                groups.push(ProxyGroupInfo {
                    name: raw.name.clone(),
                    group_type: raw.proxy_type.clone(),
                    now: raw.now.clone().unwrap_or_default(),
                    fixed: raw.fixed.clone().filter(|s| !s.is_empty()),
                    all: raw.all.clone().unwrap_or_default(),
                    selectable,
                });
            }

            let delay = match raw.history.last() {
                Some(entry) if entry.delay > 0 => DelayStatus::Ok(entry.delay),
                Some(_) => DelayStatus::Timeout,
                None => DelayStatus::Untested,
            };

            nodes.insert(
                name.clone(),
                ProxyNodeInfo {
                    name: raw.name.clone(),
                    protocol: normalize_protocol(&raw.proxy_type),
                    delay,
                    region_code: infer_region_code(&raw.name),
                    badge_color_idx: badge_color_index(&raw.name),
                },
            );
        }

        // Sort groups: primary Selector groups first, preserving config order from GLOBAL
        groups.sort_by(|a, b| {
            let a_sel = a.group_type.eq_ignore_ascii_case("Selector");
            let b_sel = b.group_type.eq_ignore_ascii_case("Selector");
            let pos_a = global_order
                .iter()
                .position(|n| n == &a.name)
                .unwrap_or(usize::MAX);
            let pos_b = global_order
                .iter()
                .position(|n| n == &b.name)
                .unwrap_or(usize::MAX);
            b_sel
                .cmp(&a_sel)
                .then_with(|| pos_a.cmp(&pos_b))
                .then_with(|| a.name.cmp(&b.name))
        });

        // Include GLOBAL at the end so Global mode also has a dedicated group if needed
        if let Some(global) = resp.proxies.get("GLOBAL") {
            groups.push(ProxyGroupInfo {
                name: "GLOBAL".to_string(),
                group_type: global.proxy_type.clone(),
                now: global.now.clone().unwrap_or_default(),
                fixed: global.fixed.clone().filter(|s| !s.is_empty()),
                all: global.all.clone().unwrap_or_default(),
                selectable: true,
            });
        }

        Ok((groups, nodes))
    }

    pub async fn select_proxy(&self, group: &str, node: &str) -> Result<()> {
        let encoded = urlencoding::encode(group);
        let body = serde_json::json!({ "name": node });
        let resp = self
            .client
            .put(format!("{}/proxies/{encoded}", self.base_url))
            .header("Authorization", self.auth_header())
            .json(&body)
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(anyhow!("切换节点失败 ({status}): {text}"));
        }
        Ok(())
    }

    /// Clear manual fixed node on a URLTest / Fallback group so Mihomo resumes automatic selection.
    pub async fn unfix_proxy(&self, group: &str) -> Result<()> {
        let encoded = urlencoding::encode(group);
        let resp = self
            .client
            .delete(format!("{}/proxies/{encoded}", self.base_url))
            .header("Authorization", self.auth_header())
            .send()
            .await?;
        if !resp.status().is_success() {
            let status = resp.status();
            let text = resp.text().await.unwrap_or_default();
            return Err(anyhow!("恢复自动选择失败 ({status}): {text}"));
        }
        Ok(())
    }

    pub async fn test_proxy_delay(&self, node: &str, timeout_ms: u32) -> Result<Option<u32>> {
        let encoded = urlencoding::encode(node);
        let url = format!(
            "{}/proxies/{encoded}/delay?timeout={timeout_ms}&url=http%3A%2F%2Fwww.gstatic.com%2Fgenerate_204",
            self.base_url
        );
        let resp = self
            .client
            .get(url)
            .header("Authorization", self.auth_header())
            .timeout(Duration::from_millis(timeout_ms as u64 + 1500))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(None);
        }
        let data: DelayResp = resp.json().await?;
        if data.delay == 0 {
            Ok(None)
        } else {
            Ok(Some(data.delay))
        }
    }

    pub async fn test_group_delays(
        &self,
        group: &str,
        timeout_ms: u32,
    ) -> Result<HashMap<String, u32>> {
        let encoded = urlencoding::encode(group);
        let url = format!(
            "{}/group/{encoded}/delay?timeout={timeout_ms}&url=http%3A%2F%2Fwww.gstatic.com%2Fgenerate_204",
            self.base_url
        );
        let resp = self
            .client
            .get(url)
            .header("Authorization", self.auth_header())
            .timeout(Duration::from_millis(timeout_ms as u64 + 4000))
            .send()
            .await?;
        if !resp.status().is_success() {
            return Ok(HashMap::new());
        }
        let map: HashMap<String, u32> = resp.json().await.unwrap_or_default();
        Ok(map)
    }

    pub async fn stream_traffic(
        &self,
        tx: mpsc::UnboundedSender<(u64, u64)>,
        mut stop_rx: tokio::sync::watch::Receiver<bool>,
    ) {
        let url = format!(
            "{}/traffic?token={}",
            self.ws_base_url,
            urlencoding::encode(&self.secret)
        );
        loop {
            if *stop_rx.borrow() {
                break;
            }
            if let Ok((mut ws, _)) = connect_async(&url).await {
                loop {
                    tokio::select! {
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() { return; }
                        }
                        msg = ws.next() => {
                            match msg {
                                Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt))) => {
                                    if let Ok(t) = serde_json::from_str::<TrafficMsg>(&txt) {
                                        let _ = tx.send((t.up, t.down));
                                    }
                                }
                                Some(Ok(_)) => {}
                                _ => break,
                            }
                        }
                    }
                }
            }
            tokio::select! {
                _ = stop_rx.changed() => {
                    if *stop_rx.borrow() { break; }
                }
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
        }
    }

    pub async fn close_all_connections(&self) -> Result<()> {
        self.client
            .delete(format!("{}/connections", self.base_url))
            .header("Authorization", self.auth_header())
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        let encoded = urlencoding::encode(id);
        self.client
            .delete(format!("{}/connections/{encoded}", self.base_url))
            .header("Authorization", self.auth_header())
            .send()
            .await?
            .error_for_status()?;
        Ok(())
    }

    pub async fn stream_connections(
        &self,
        tx: mpsc::UnboundedSender<Vec<ConnectionRecord>>,
        mut stop_rx: tokio::sync::watch::Receiver<bool>,
    ) {
        let url = format!(
            "{}/connections?interval=500&token={}",
            self.ws_base_url,
            urlencoding::encode(&self.secret)
        );
        loop {
            if *stop_rx.borrow() {
                break;
            }
            if let Ok((mut ws, _)) = connect_async(&url).await {
                loop {
                    tokio::select! {
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() { return; }
                        }
                        msg = ws.next() => {
                            match msg {
                                Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt))) => {
                                    match parse_connections_frame(&txt) {
                                        Ok(list) => {
                                            let _ = tx.send(list);
                                        }
                                        Err(err) => {
                                            tracing::warn!("解析 /connections 推送帧失败: {err}");
                                        }
                                    }
                                }
                                Some(Ok(_)) => {}
                                _ => break,
                            }
                        }
                    }
                }
            }
            tokio::select! {
                _ = stop_rx.changed() => {
                    if *stop_rx.borrow() { break; }
                }
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
        }
    }

    pub async fn stream_logs(
        &self,
        level: &str,
        tx: mpsc::UnboundedSender<CoreLogEntry>,
        mut stop_rx: tokio::sync::watch::Receiver<bool>,
    ) {
        let url = format!(
            "{}/logs?level={}&token={}",
            self.ws_base_url,
            urlencoding::encode(level),
            urlencoding::encode(&self.secret)
        );
        loop {
            if *stop_rx.borrow() {
                break;
            }
            if let Ok((mut ws, _)) = connect_async(&url).await {
                loop {
                    tokio::select! {
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() { return; }
                        }
                        msg = ws.next() => {
                            match msg {
                                Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt))) => {
                                    if let Ok(log) = serde_json::from_str::<RawLogMsg>(&txt) {
                                        let _ = tx.send(CoreLogEntry {
                                            timestamp: Local::now().format("%H:%M:%S").to_string(),
                                            level: log.level.to_uppercase(),
                                            message: log.payload,
                                        });
                                    }
                                }
                                Some(Ok(_)) => {}
                                _ => break,
                            }
                        }
                    }
                }
            }
            tokio::select! {
                _ = stop_rx.changed() => {
                    if *stop_rx.borrow() { break; }
                }
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
        }
    }

    pub async fn stream_memory(
        &self,
        tx: mpsc::UnboundedSender<u64>,
        mut stop_rx: tokio::sync::watch::Receiver<bool>,
    ) {
        let url = format!(
            "{}/memory?token={}",
            self.ws_base_url,
            urlencoding::encode(&self.secret)
        );
        loop {
            if *stop_rx.borrow() {
                break;
            }
            if let Ok((mut ws, _)) = connect_async(&url).await {
                loop {
                    tokio::select! {
                        _ = stop_rx.changed() => {
                            if *stop_rx.borrow() { return; }
                        }
                        msg = ws.next() => {
                            match msg {
                                Some(Ok(tokio_tungstenite::tungstenite::Message::Text(txt))) => {
                                    if let Ok(mem) = serde_json::from_str::<MemoryMsg>(&txt) {
                                        let _ = tx.send(mem.inuse);
                                    }
                                }
                                Some(Ok(_)) => {}
                                _ => break,
                            }
                        }
                    }
                }
            }
            tokio::select! {
                _ = stop_rx.changed() => {
                    if *stop_rx.borrow() { break; }
                }
                _ = tokio::time::sleep(Duration::from_secs(2)) => {}
            }
        }
    }
}

fn normalize_protocol(raw: &str) -> String {
    match raw.to_ascii_lowercase().as_str() {
        "vless" => "VLESS".to_string(),
        "vmess" => "VMess".to_string(),
        "trojan" => "Trojan".to_string(),
        "hysteria2" => "Hysteria2".to_string(),
        "hysteria" => "Hysteria".to_string(),
        "shadowsocks" | "ss" => "Shadowsocks".to_string(),
        "shadowsocksr" | "ssr" => "SSR".to_string(),
        "tuic" => "TUIC".to_string(),
        "wireguard" => "WireGuard".to_string(),
        "anytls" => "AnyTLS".to_string(),
        "masque" => "MASQUE".to_string(),
        "trusttunnel" => "TrustTunnel".to_string(),
        "snell" => "Snell".to_string(),
        "http" => "HTTP".to_string(),
        "socks5" => "SOCKS5".to_string(),
        "ssh" => "SSH".to_string(),
        "direct" => "DIRECT".to_string(),
        "reject" | "rejectdrop" => "REJECT".to_string(),
        "pass" | "passrule" => "PASS".to_string(),
        "compatible" => "COMPATIBLE".to_string(),
        "selector" => "策略组".to_string(),
        "urltest" => "自动测速".to_string(),
        "fallback" => "故障转移".to_string(),
        "loadbalance" => "负载均衡".to_string(),
        "relay" => "链式代理".to_string(),
        _ => raw.to_string(),
    }
}

/// Parse a `/connections` JSON payload from either `meow-rs` (numeric `destinationPort`, nullable `destinationIP`)
/// or Mihomo (string `destinationPort`).
pub fn parse_connections_frame(txt: &str) -> Result<Vec<ConnectionRecord>> {
    let parsed: ConnectionsMsg = serde_json::from_str(txt)?;
    let list = parsed
        .connections
        .unwrap_or_default()
        .into_iter()
        .map(|raw| {
            let host = if !raw.metadata.host.is_empty() {
                raw.metadata.host
            } else if !raw.metadata.sniff_host.is_empty() {
                raw.metadata.sniff_host
            } else {
                raw.metadata.destination_ip
            };
            let process = if !raw.metadata.process.is_empty() {
                raw.metadata.process
            } else {
                Path::new(&raw.metadata.process_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string()
            };
            let chain = raw
                .chains
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join(" → ");
            ConnectionRecord {
                id: raw.id,
                host,
                dst_port: raw.metadata.destination_port,
                network: raw.metadata.network.to_uppercase(),
                conn_type: raw.metadata.conn_type,
                process,
                rule: raw.rule,
                rule_payload: raw.rule_payload,
                chain,
                upload: raw.upload,
                download: raw.download,
                start: raw.start,
                active: true,
            }
        })
        .collect();
    Ok(list)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_meow_rs_numeric_port_and_null_destination_ip() {
        let payload = r#"{
            "uploadTotal": 1200,
            "downloadTotal": 4800,
            "memory": 16035840,
            "connections": [
                {
                    "id": "3beeb604-4dbc-452c-ad19-7340427796df",
                    "metadata": {
                        "network": "tcp",
                        "type": "Https",
                        "sourceIP": "127.0.0.1",
                        "destinationIP": null,
                        "sourcePort": 52600,
                        "destinationPort": 443,
                        "host": "api.github.com",
                        "dnsMode": "normal",
                        "process": "git.exe",
                        "processPath": "C:\\Program Files\\Git\\bin\\git.exe",
                        "uid": null,
                        "dscp": 0,
                        "sourceGeoIP": [],
                        "destinationGeoIP": [],
                        "sniffHost": "",
                        "inboundName": "",
                        "inboundPort": 0,
                        "specialProxy": "",
                        "rematchName": ""
                    },
                    "upload": 512,
                    "download": 2048,
                    "start": "2026-12-31T04:55:31Z",
                    "chains": ["JP 节点", "CFPilot"],
                    "rule": "DomainSuffix",
                    "rulePayload": "github.com"
                },
                {
                    "id": "c2",
                    "metadata": {
                        "network": "tcp",
                        "type": "Http",
                        "destinationIP": "127.0.0.1",
                        "destinationPort": "8080",
                        "host": "",
                        "sniffHost": "example.org",
                        "process": "",
                        "processPath": ""
                    },
                    "upload": 10,
                    "download": 20,
                    "start": "2026-12-31T04:55:32Z",
                    "chains": ["DIRECT"],
                    "rule": "Match",
                    "rulePayload": ""
                }
            ]
        }"#;

        let conns = parse_connections_frame(payload).expect("should parse meow-rs connections");
        assert_eq!(conns.len(), 2);
        assert_eq!(conns[0].host, "api.github.com");
        assert_eq!(conns[0].dst_port, "443");
        assert_eq!(conns[0].network, "TCP");
        assert_eq!(conns[0].process, "git.exe");
        assert_eq!(conns[0].chain, "CFPilot → JP 节点");
        assert_eq!(conns[0].upload, 512);
        assert_eq!(conns[0].download, 2048);

        assert_eq!(conns[1].host, "example.org");
        assert_eq!(conns[1].dst_port, "8080");
        assert_eq!(conns[1].chain, "DIRECT");
    }
}
