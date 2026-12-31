use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ProxyMode {
    #[default]
    Rule,
    Global,
    Direct,
}

impl ProxyMode {
    pub fn as_mihomo_str(&self) -> &'static str {
        match self {
            ProxyMode::Rule => "rule",
            ProxyMode::Global => "global",
            ProxyMode::Direct => "direct",
        }
    }

    pub fn from_mihomo_str(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "global" => ProxyMode::Global,
            "direct" => ProxyMode::Direct,
            _ => ProxyMode::Rule,
        }
    }

    pub fn display_zh(&self) -> &'static str {
        match self {
            ProxyMode::Rule => "规则分流",
            ProxyMode::Global => "全局代理",
            ProxyMode::Direct => "直接连接",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubscriptionType {
    Remote,
    Local,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Subscription {
    pub id: String,
    pub name: String,
    pub url: Option<String>,
    /// File name stored inside `<data_dir>/profiles/`
    pub file_name: String,
    pub sub_type: SubscriptionType,
    #[serde(default)]
    pub used_bytes: u64,
    #[serde(default)]
    pub total_bytes: u64,
    #[serde(default)]
    pub expire_timestamp: Option<i64>,
    pub updated_at: DateTime<Utc>,
}

impl Subscription {
    pub fn used_gb(&self) -> f64 {
        self.used_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    }

    pub fn total_gb(&self) -> f64 {
        self.total_bytes as f64 / (1024.0 * 1024.0 * 1024.0)
    }

    pub fn usage_percent(&self) -> f32 {
        if self.total_bytes == 0 {
            return 0.0;
        }
        ((self.used_bytes as f64 / self.total_bytes as f64) * 100.0).clamp(0.0, 100.0) as f32
    }

    pub fn days_left(&self) -> Option<i64> {
        let expire = self.expire_timestamp?;
        if expire <= 0 {
            return None;
        }
        let now = Utc::now().timestamp();
        let diff_secs = expire - now;
        if diff_secs <= 0 {
            Some(0)
        } else {
            Some((diff_secs + 86399) / 86400)
        }
    }

    pub fn quota_text(&self) -> String {
        if self.sub_type == SubscriptionType::Local && self.total_bytes == 0 {
            "本地 YAML · 无限制".to_string()
        } else if self.total_bytes == 0 {
            "流量信息未提供".to_string()
        } else {
            format!("{:.1} / {:.0} GB", self.used_gb(), self.total_gb())
        }
    }

    pub fn relative_updated_zh(&self) -> String {
        if self.sub_type == SubscriptionType::Local {
            return "本地 YAML".to_string();
        }
        let diff = Utc::now().signed_duration_since(self.updated_at);
        let secs = diff.num_seconds().max(0);
        if secs < 60 {
            "刚刚更新".to_string()
        } else if secs < 3600 {
            format!("{} 分钟前", secs / 60)
        } else if secs < 86400 {
            format!("{} 小时前", secs / 3600)
        } else {
            format!("{} 天前", secs / 86400)
        }
    }

    pub fn footer_text(&self) -> String {
        match self.days_left() {
            Some(days) => format!("剩余 {} 天 · {}", days, self.relative_updated_zh()),
            None => self.relative_updated_zh(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DelayStatus {
    #[default]
    Untested,
    Testing,
    Ok(u32),
    Timeout,
}

#[derive(Debug, Clone)]
pub struct ProxyNodeInfo {
    pub name: String,
    pub protocol: String,
    pub delay: DelayStatus,
    pub region_code: String,
    pub badge_color_idx: usize,
}

#[derive(Debug, Clone)]
pub struct ProxyGroupInfo {
    pub name: String,
    pub group_type: String,
    pub now: String,
    pub fixed: Option<String>,
    pub all: Vec<String>,
    pub selectable: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct TrafficStats {
    pub up_bytes_per_sec: u64,
    pub down_bytes_per_sec: u64,
    pub active_connections: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CoreRunMode {
    #[default]
    Stopped,
    Sidecar,
    Service,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum ServiceInstallStatus {
    #[default]
    NotInstalled,
    Stopped,
    /// Legacy service version (e.g. pre-meow-rs) is installed and needs one-click upgrade.
    Outdated {
        version: String,
    },
    Running {
        version: String,
        service_pid: u32,
        core_running: bool,
        core_pid: Option<u32>,
    },
    Error(String),
}

impl ServiceInstallStatus {
    pub fn is_running(&self) -> bool {
        matches!(self, ServiceInstallStatus::Running { .. })
    }

    pub fn is_installed(&self) -> bool {
        !matches!(self, ServiceInstallStatus::NotInstalled)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum CustomRuleType {
    #[default]
    DomainSuffix,
    Domain,
    DomainKeyword,
    IpCidr,
    ProcessName,
}

impl CustomRuleType {
    pub fn as_mihomo_str(&self) -> &'static str {
        match self {
            CustomRuleType::DomainSuffix => "DOMAIN-SUFFIX",
            CustomRuleType::Domain => "DOMAIN",
            CustomRuleType::DomainKeyword => "DOMAIN-KEYWORD",
            CustomRuleType::IpCidr => "IP-CIDR",
            CustomRuleType::ProcessName => "PROCESS-NAME",
        }
    }

    pub fn label_zh(&self) -> &'static str {
        match self {
            CustomRuleType::DomainSuffix => "域名后缀",
            CustomRuleType::Domain => "完整域名",
            CustomRuleType::DomainKeyword => "域名关键词",
            CustomRuleType::IpCidr => "IP 段",
            CustomRuleType::ProcessName => "进程名",
        }
    }

    pub fn all() -> &'static [CustomRuleType] {
        &[
            CustomRuleType::DomainSuffix,
            CustomRuleType::Domain,
            CustomRuleType::DomainKeyword,
            CustomRuleType::IpCidr,
            CustomRuleType::ProcessName,
        ]
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CustomRule {
    pub id: String,
    pub enabled: bool,
    pub rule_type: CustomRuleType,
    pub payload: String,
    pub target: String,
}

impl CustomRule {
    pub fn to_mihomo_rule_line(&self) -> String {
        let base = format!(
            "{},{},{}",
            self.rule_type.as_mihomo_str(),
            self.payload.trim(),
            self.target.trim()
        );
        if self.rule_type == CustomRuleType::IpCidr && !self.payload.contains(',') {
            format!("{base},no-resolve")
        } else {
            base
        }
    }
}

#[derive(Debug, Clone)]
pub struct ConnectionRecord {
    pub id: String,
    pub host: String,
    pub dst_port: String,
    pub network: String,
    pub conn_type: String,
    pub process: String,
    pub rule: String,
    pub rule_payload: String,
    pub chain: String,
    pub upload: u64,
    pub download: u64,
    pub start: String,
    pub active: bool,
}

#[derive(Debug, Clone)]
pub struct CoreLogEntry {
    pub timestamp: String,
    pub level: String,
    pub message: String,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MemorySnapshot {
    pub app_pid: u32,
    pub app_bytes: u64,
    pub core_pid: Option<u32>,
    pub core_bytes: u64,
    pub service_pid: Option<u32>,
    pub service_bytes: u64,
}

impl MemorySnapshot {
    pub fn total_bytes(&self) -> u64 {
        self.app_bytes
            .saturating_add(self.core_bytes)
            .saturating_add(self.service_bytes)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "kebab-case")]
pub enum DnsEnhancedMode {
    #[default]
    FakeIp,
    RedirHost,
}

impl DnsEnhancedMode {
    pub fn as_mihomo_str(&self) -> &'static str {
        match self {
            DnsEnhancedMode::FakeIp => "fake-ip",
            DnsEnhancedMode::RedirHost => "redir-host",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DnsOverrideConfig {
    /// Master switch: when true, overrides subscription's `dns:` block with higher priority.
    #[serde(default)]
    pub enable: bool,
    #[serde(default)]
    pub listen: String,
    #[serde(default)]
    pub ipv6: bool,
    #[serde(default)]
    pub enhanced_mode: DnsEnhancedMode,
    #[serde(default = "default_fake_ip_range")]
    pub fake_ip_range: String,
    #[serde(default = "default_true")]
    pub respect_rules: bool,
    #[serde(default = "default_true")]
    pub use_hosts: bool,
    #[serde(default = "default_true")]
    pub use_system_hosts: bool,
    #[serde(default = "default_dns_bootstrap")]
    pub default_nameserver: Vec<String>,
    #[serde(default = "default_dns_nameservers")]
    pub nameserver: Vec<String>,
    #[serde(default = "default_dns_fallback")]
    pub fallback: Vec<String>,
    #[serde(default = "default_dns_proxy_server")]
    pub proxy_server_nameserver: Vec<String>,
    #[serde(default = "default_fake_ip_filter")]
    pub fake_ip_filter: Vec<String>,
    #[serde(default = "default_true")]
    pub fallback_filter_geoip: bool,
    #[serde(default = "default_geoip_code")]
    pub fallback_filter_geoip_code: String,
}

fn default_fake_ip_range() -> String {
    "198.18.0.1/16".to_string()
}

fn default_dns_bootstrap() -> Vec<String> {
    vec!["223.5.5.5".to_string(), "119.29.29.29".to_string()]
}

fn default_dns_nameservers() -> Vec<String> {
    vec![
        "https://doh.pub/dns-query".to_string(),
        "https://dns.alidns.com/dns-query".to_string(),
    ]
}

fn default_dns_fallback() -> Vec<String> {
    vec![
        "https://1.1.1.1/dns-query".to_string(),
        "https://8.8.8.8/dns-query".to_string(),
    ]
}

fn default_dns_proxy_server() -> Vec<String> {
    vec![
        "https://doh.pub/dns-query".to_string(),
        "223.5.5.5".to_string(),
    ]
}

fn default_fake_ip_filter() -> Vec<String> {
    vec![
        "*.lan".to_string(),
        "*.local".to_string(),
        "+.msftconnecttest.com".to_string(),
        "+.msftncsi.com".to_string(),
        "localhost.ptlogin2.qq.com".to_string(),
    ]
}

fn default_geoip_code() -> String {
    "CN".to_string()
}

impl Default for DnsOverrideConfig {
    fn default() -> Self {
        Self {
            enable: false,
            listen: String::new(),
            ipv6: false,
            enhanced_mode: DnsEnhancedMode::FakeIp,
            fake_ip_range: default_fake_ip_range(),
            respect_rules: true,
            use_hosts: true,
            use_system_hosts: true,
            default_nameserver: default_dns_bootstrap(),
            nameserver: default_dns_nameservers(),
            fallback: default_dns_fallback(),
            proxy_server_nameserver: default_dns_proxy_server(),
            fake_ip_filter: default_fake_ip_filter(),
            fallback_filter_geoip: true,
            fallback_filter_geoip_code: default_geoip_code(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppSettings {
    pub active_profile_id: Option<String>,
    #[serde(default)]
    pub proxy_mode: ProxyMode,
    #[serde(default)]
    pub sys_proxy: bool,
    #[serde(default)]
    pub tun_mode: bool,
    #[serde(default = "default_mixed_port")]
    pub mixed_port: u16,
    #[serde(default = "default_controller_port")]
    pub controller_port: u16,
    #[serde(default = "default_controller_secret")]
    pub controller_secret: String,
    #[serde(default)]
    pub allow_lan: bool,
    #[serde(default = "default_tun_stack")]
    pub tun_stack: String,
    #[serde(default)]
    pub auto_start: bool,
    #[serde(default = "default_true")]
    pub close_to_tray: bool,
    #[serde(default = "default_true")]
    pub auto_latency_test: bool,
    #[serde(default)]
    pub custom_rules: Vec<CustomRule>,
    #[serde(default)]
    pub dns_override: DnsOverrideConfig,
}

fn default_true() -> bool {
    true
}

fn default_mixed_port() -> u16 {
    7890
}

fn default_controller_port() -> u16 {
    19090
}

fn default_controller_secret() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

fn default_tun_stack() -> String {
    "lwip".to_string()
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            active_profile_id: None,
            proxy_mode: ProxyMode::Rule,
            sys_proxy: false,
            tun_mode: false,
            mixed_port: default_mixed_port(),
            controller_port: default_controller_port(),
            controller_secret: default_controller_secret(),
            allow_lan: false,
            tun_stack: default_tun_stack(),
            auto_start: false,
            close_to_tray: true,
            auto_latency_test: true,
            custom_rules: Vec::new(),
            dns_override: DnsOverrideConfig::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct PersistedState {
    #[serde(default)]
    pub initialized: bool,
    pub settings: AppSettings,
    pub subscriptions: Vec<Subscription>,
}

/// Format bytes/sec into compact human-readable speed like `1.8 MB/s`, `420 KB/s`, `0 B/s`.
pub fn format_speed(bytes_per_sec: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes_per_sec as f64;
    if b >= GB {
        format!("{:.1} GB/s", b / GB)
    } else if b >= MB {
        format!("{:.1} MB/s", b / MB)
    } else if b >= KB {
        format!("{:.0} KB/s", b / KB)
    } else {
        format!("{} B/s", bytes_per_sec)
    }
}

/// Format total byte volumes like `1.24 GB`, `48.2 MB`, `512 KB`, `0 B`.
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    const TB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        format!("{:.2} GB", b / GB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.1} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Infer a cute 2-letter region badge code from a proxy node name.
pub fn infer_region_code(name: &str) -> String {
    let upper = name.to_uppercase();
    let checks: &[(&[&str], &str)] = &[
        (&["香港", "HONG KONG", "HONGKONG", "🇭🇰", "HK"], "HK"),
        (&["日本", "东京", "大阪", "TOKYO", "OSAKA", "JAPAN", "🇯🇵", "JP"], "JP"),
        (&["新加坡", "狮城", "SINGAPORE", "🇸🇬", "SG"], "SG"),
        (&["美国", "洛杉矶", "硅谷", "西雅图", "纽约", "圣何塞", "USA", "UNITED STATES", "🇺🇸", "US"], "US"),
        (&["台湾", "台北", "高雄", "TAIWAN", "🇹🇼", "TW"], "TW"),
        (&["韩国", "首尔", "KOREA", "🇰🇷", "KR"], "KR"),
        (&["英国", "伦敦", "LONDON", "UK", "🇬🇧", "GB"], "UK"),
        (&["德国", "法兰克福", "GERMANY", "🇩🇪", "DE"], "DE"),
        (&["法国", "巴黎", "FRANCE", "🇫🇷", "FR"], "FR"),
        (&["荷兰", "阿姆斯特丹", "NETHERLANDS", "🇳🇱", "NL"], "NL"),
        (&["加拿大", "多伦多", "温哥华", "CANADA", "🇨🇦", "CA"], "CA"),
        (&["澳大利亚", "悉尼", "AUSTRALIA", "🇦🇺", "AU"], "AU"),
        (&["印度", "孟买", "INDIA", "🇮🇳", "IN"], "IN"),
        (&["俄罗斯", "莫斯科", "RUSSIA", "🇷🇺", "RU"], "RU"),
        (&["土耳其", "伊斯坦布尔", "TURKEY", "🇹🇷", "TR"], "TR"),
        (&["DIRECT", "直连"], "DR"),
        (&["REJECT", "拒绝"], "RJ"),
    ];

    for (patterns, code) in checks {
        for pat in *patterns {
            if upper.contains(pat) || name.contains(pat) {
                return (*code).to_string();
            }
        }
    }

    // Fallback: first 2 ASCII alphanumeric chars or "ND"
    let ascii: String = upper
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(2)
        .collect();
    if ascii.len() == 2 {
        ascii
    } else {
        "ND".to_string()
    }
}

/// Deterministic pastel badge index (0..6) based on node name.
pub fn badge_color_index(name: &str) -> usize {
    let mut hash: usize = 5381;
    for b in name.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(b as usize);
    }
    hash % 6
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_traffic_speeds() {
        assert_eq!(format_speed(0), "0 B/s");
        assert_eq!(format_speed(512), "512 B/s");
        assert_eq!(format_speed(420 * 1024), "420 KB/s");
        assert_eq!(format_speed((1.8 * 1024.0 * 1024.0) as u64), "1.8 MB/s");
    }

    #[test]
    fn infers_region_codes() {
        assert_eq!(infer_region_code("🇭🇰 香港 BGP 01"), "HK");
        assert_eq!(infer_region_code("东京 SoftBank 01"), "JP");
        assert_eq!(infer_region_code("新加坡 Azure 01"), "SG");
        assert_eq!(infer_region_code("洛杉矶 CN2 GIA"), "US");
        assert_eq!(infer_region_code("DIRECT"), "DR");
    }
}
