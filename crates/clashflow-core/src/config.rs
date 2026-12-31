use anyhow::{Context, Result, anyhow};
use clashflow_common::{AppSettings, DnsEnhancedMode, DnsOverrideConfig};
use serde_yaml_ng::{Mapping, Value};

/// Built-in minimal valid Clash/meow-rs starter profile used before the user imports a subscription.
pub const DEFAULT_STARTER_YAML: &str = r#"mixed-port: 7890
allow-lan: false
mode: rule
log-level: info
unified-delay: true
tcp-concurrent: true

dns:
  enable: true
  ipv6: false
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  default-nameserver:
    - 223.5.5.5
    - 119.29.29.29
  nameserver:
    - https://doh.pub/dns-query
    - https://dns.alidns.com/dns-query

proxies: []

proxy-groups:
  - name: "节点选择"
    type: select
    proxies:
      - DIRECT

rules:
  - MATCH,节点选择
"#;

/// Merge user runtime overrides (port, mode, external-controller, secret, TUN, DNS)
/// into the active subscription YAML without mutating the original profile file.
pub fn build_runtime_config(profile_yaml: &str, settings: &AppSettings) -> Result<String> {
    let mut doc: Value = serde_yaml_ng::from_str(profile_yaml)
        .context("解析订阅配置 YAML 失败，请确认订阅内容格式正确")?;

    let root = doc
        .as_mapping_mut()
        .ok_or_else(|| anyhow!("订阅 YAML 根节点必须是对象映射"))?;

    set_key(root, "mixed-port", Value::from(settings.mixed_port));
    set_key(root, "allow-lan", Value::from(settings.allow_lan));
    set_key(root, "mode", Value::from(settings.proxy_mode.as_mihomo_str()));
    set_key(root, "log-level", Value::from("info"));
    set_key(root, "unified-delay", Value::from(true));
    set_key(root, "tcp-concurrent", Value::from(true));
    set_key(
        root,
        "external-controller",
        Value::from(format!("127.0.0.1:{}", settings.controller_port)),
    );
    set_key(root, "secret", Value::from(settings.controller_secret.clone()));

    // Remove legacy conflicting port keys if present so mixed-port stays authoritative
    root.remove(Value::from("port"));
    root.remove(Value::from("socks-port"));

    // Configure TUN block (clean meow-rs schema, stripping Mihomo-only unsupported keys)
    let mut tun_map = root
        .get(Value::from("tun"))
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();

    tun_map.remove(Value::from("strict-route"));
    tun_map.remove(Value::from("auto-detect-interface"));
    tun_map.remove(Value::from("auto-redirect"));
    tun_map.remove(Value::from("endpoint-independent-nat"));

    set_key(&mut tun_map, "enable", Value::from(settings.tun_mode));
    if settings.tun_mode {
        let normalized_stack = normalize_meow_tun_stack(&settings.tun_stack);
        set_key(&mut tun_map, "stack", Value::from(normalized_stack));
        set_key(&mut tun_map, "auto-route", Value::from(true));
        if !tun_map.contains_key(Value::from("mtu")) {
            set_key(&mut tun_map, "mtu", Value::from(9000u64));
        }
        set_key(
            &mut tun_map,
            "dns-hijack",
            Value::Sequence(vec![Value::from("any:53"), Value::from("tcp://any:53")]),
        );

        // meow-rs TUN requires fake-ip DNS to match domain rules; only inject fallback defaults if user DNS override is off
        if !settings.dns_override.enable {
            ensure_dns_for_tun(root);
        }
    }
    set_key(root, "tun", Value::Mapping(tun_map));

    // User DNS Override (Clash Verge Rev style): strictly overrides subscription's `dns:` block
    // and survives subscription updates / profile switches untouched.
    if settings.dns_override.enable {
        apply_dns_override(root, &settings.dns_override);
    }

    // Prepend user-defined custom routing rules to the top of `rules:` so they have highest priority
    let custom_lines: Vec<Value> = settings
        .custom_rules
        .iter()
        .filter(|r| r.enabled && !r.payload.trim().is_empty() && !r.target.trim().is_empty())
        .map(|r| Value::from(r.to_mihomo_rule_line()))
        .collect();

    if !custom_lines.is_empty() {
        let mut merged_rules = custom_lines;
        if let Some(existing) = root.get(Value::from("rules")).and_then(|v| v.as_sequence()) {
            merged_rules.extend(existing.iter().cloned());
        } else {
            merged_rules.push(Value::from("MATCH,DIRECT"));
        }
        set_key(root, "rules", Value::Sequence(merged_rules));
    }

    serde_yaml_ng::to_string(&doc).context("序列化运行时配置失败")
}

fn apply_dns_override(root: &mut Mapping, cfg: &DnsOverrideConfig) {
    let mut dns_map = Mapping::new();
    set_key(&mut dns_map, "enable", Value::from(true));

    let listen = cfg.listen.trim();
    if !listen.is_empty() {
        set_key(&mut dns_map, "listen", Value::from(listen));
    }

    set_key(&mut dns_map, "ipv6", Value::from(cfg.ipv6));
    set_key(
        &mut dns_map,
        "enhanced-mode",
        Value::from(cfg.enhanced_mode.as_mihomo_str()),
    );

    if cfg.enhanced_mode == DnsEnhancedMode::FakeIp {
        let range = cfg.fake_ip_range.trim();
        set_key(
            &mut dns_map,
            "fake-ip-range",
            Value::from(if range.is_empty() {
                "198.18.0.1/16"
            } else {
                range
            }),
        );
        let filters = clean_list(&cfg.fake_ip_filter);
        if !filters.is_empty() {
            set_key(&mut dns_map, "fake-ip-filter", to_yaml_seq(&filters));
        }
    }

    set_key(&mut dns_map, "use-hosts", Value::from(cfg.use_hosts));
    set_key(
        &mut dns_map,
        "use-system-hosts",
        Value::from(cfg.use_system_hosts),
    );

    let default_ns = clean_list(&cfg.default_nameserver);
    let effective_default_ns = if default_ns.is_empty() && cfg.respect_rules {
        // meow-rs rejects `respect-rules: true` with hostname upstreams when `default-nameserver` is empty
        vec!["223.5.5.5".to_string(), "119.29.29.29".to_string()]
    } else {
        default_ns.clone()
    };
    if !effective_default_ns.is_empty() {
        set_key(
            &mut dns_map,
            "default-nameserver",
            to_yaml_seq(&effective_default_ns),
        );
    }

    let nameservers = clean_list(&cfg.nameserver);
    let effective_ns = if nameservers.is_empty() {
        vec!["223.5.5.5".to_string(), "119.29.29.29".to_string()]
    } else {
        nameservers
    };
    set_key(&mut dns_map, "nameserver", to_yaml_seq(&effective_ns));

    let proxy_ns = clean_list(&cfg.proxy_server_nameserver);
    if !proxy_ns.is_empty() {
        set_key(
            &mut dns_map,
            "proxy-server-nameserver",
            to_yaml_seq(&proxy_ns),
        );
    }

    // meow-rs / Mihomo requires `proxy-server-nameserver` when `respect-rules` is enabled
    if cfg.respect_rules {
        if proxy_ns.is_empty() {
            let fallback_proxy_ns = if !effective_default_ns.is_empty() {
                effective_default_ns.clone()
            } else {
                vec!["223.5.5.5".to_string()]
            };
            set_key(
                &mut dns_map,
                "proxy-server-nameserver",
                to_yaml_seq(&fallback_proxy_ns),
            );
        }
        set_key(&mut dns_map, "respect-rules", Value::from(true));
    } else {
        set_key(&mut dns_map, "respect-rules", Value::from(false));
    }

    let fallbacks = clean_list(&cfg.fallback);
    if !fallbacks.is_empty() {
        set_key(&mut dns_map, "fallback", to_yaml_seq(&fallbacks));
        let mut ff_map = Mapping::new();
        set_key(&mut ff_map, "geoip", Value::from(cfg.fallback_filter_geoip));
        let geoip_code = cfg.fallback_filter_geoip_code.trim();
        set_key(
            &mut ff_map,
            "geoip-code",
            Value::from(if geoip_code.is_empty() {
                "CN"
            } else {
                geoip_code
            }),
        );
        set_key(&mut dns_map, "fallback-filter", Value::Mapping(ff_map));
    }

    set_key(root, "dns", Value::Mapping(dns_map));
}

fn clean_list(items: &[String]) -> Vec<String> {
    items
        .iter()
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .map(ToString::to_string)
        .collect()
}

fn to_yaml_seq(items: &[String]) -> Value {
    Value::Sequence(items.iter().cloned().map(Value::from).collect())
}

fn ensure_dns_for_tun(root: &mut Mapping) {
    let mut dns_map = root
        .get(Value::from("dns"))
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();

    set_key(&mut dns_map, "enable", Value::from(true));
    if !dns_map.contains_key(Value::from("enhanced-mode")) {
        set_key(&mut dns_map, "enhanced-mode", Value::from("fake-ip"));
    }
    if !dns_map.contains_key(Value::from("fake-ip-range")) {
        set_key(&mut dns_map, "fake-ip-range", Value::from("198.18.0.1/16"));
    }
    if !dns_map.contains_key(Value::from("default-nameserver")) {
        set_key(
            &mut dns_map,
            "default-nameserver",
            Value::Sequence(vec![Value::from("223.5.5.5"), Value::from("119.29.29.29")]),
        );
    }
    if !dns_map.contains_key(Value::from("nameserver")) {
        set_key(
            &mut dns_map,
            "nameserver",
            Value::Sequence(vec![
                Value::from("https://doh.pub/dns-query"),
                Value::from("https://dns.alidns.com/dns-query"),
            ]),
        );
    }

    set_key(root, "dns", Value::Mapping(dns_map));
}

pub fn normalize_meow_tun_stack(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "system" => "system",
        "mixed" => "mixed",
        // meow-rs userspace stack is lwIP; map legacy `gvisor` or unknown values cleanly to `lwip`
        _ => "lwip",
    }
}

fn set_key(map: &mut Mapping, key: &str, value: Value) {
    map.insert(Value::from(key), value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use clashflow_common::ProxyMode;

    #[test]
    fn runtime_config_injects_tun_and_dns() {
        let mut settings = AppSettings::default();
        settings.mixed_port = 7891;
        settings.proxy_mode = ProxyMode::Global;
        settings.tun_mode = true;
        settings.custom_rules.push(clashflow_common::CustomRule {
            id: "r1".to_string(),
            enabled: true,
            rule_type: clashflow_common::CustomRuleType::DomainSuffix,
            payload: "openai.com".to_string(),
            target: "节点选择".to_string(),
        });

        let merged = build_runtime_config("proxies: []\nrules:\n  - MATCH,DIRECT\n", &settings)
            .expect("merge should succeed");
        let parsed: Value = serde_yaml_ng::from_str(&merged).unwrap();
        assert_eq!(parsed["mixed-port"].as_u64(), Some(7891));
        assert_eq!(parsed["mode"].as_str(), Some("global"));
        assert_eq!(parsed["tun"]["enable"].as_bool(), Some(true));
        assert_eq!(parsed["tun"]["stack"].as_str(), Some("lwip"));
        assert!(parsed["tun"]["strict-route"].is_null());
        assert!(parsed["tun"]["auto-detect-interface"].is_null());
        assert_eq!(parsed["dns"]["enable"].as_bool(), Some(true));
        assert_eq!(
            parsed["rules"][0].as_str(),
            Some("DOMAIN-SUFFIX,openai.com,节点选择")
        );
        assert_eq!(parsed["rules"][1].as_str(), Some("MATCH,DIRECT"));
    }

    #[test]
    fn dns_override_takes_precedence_over_subscription_dns() {
        let sub_yaml = r#"
dns:
  enable: true
  ipv6: true
  enhanced-mode: redir-host
  nameserver:
    - 8.8.8.8
proxies: []
rules:
  - MATCH,DIRECT
"#;
        let mut settings = AppSettings::default();
        settings.dns_override.enable = true;
        settings.dns_override.listen = "127.0.0.1:1053".to_string();
        settings.dns_override.ipv6 = false;
        settings.dns_override.enhanced_mode = DnsEnhancedMode::FakeIp;
        settings.dns_override.fake_ip_range = "198.18.0.1/16".to_string();
        settings.dns_override.respect_rules = true;
        settings.dns_override.default_nameserver = vec!["223.5.5.5".to_string()];
        settings.dns_override.nameserver = vec!["https://dns.alidns.com/dns-query".to_string()];
        settings.dns_override.fallback = vec!["https://dns.cloudflare.com/dns-query".to_string()];
        settings.dns_override.proxy_server_nameserver = vec!["223.5.5.5".to_string()];

        let merged = build_runtime_config(sub_yaml, &settings).expect("merge should succeed");
        let parsed: Value = serde_yaml_ng::from_str(&merged).unwrap();

        assert_eq!(parsed["dns"]["enable"].as_bool(), Some(true));
        assert_eq!(parsed["dns"]["listen"].as_str(), Some("127.0.0.1:1053"));
        assert_eq!(parsed["dns"]["ipv6"].as_bool(), Some(false));
        assert_eq!(parsed["dns"]["enhanced-mode"].as_str(), Some("fake-ip"));
        assert_eq!(parsed["dns"]["respect-rules"].as_bool(), Some(true));
        assert_eq!(
            parsed["dns"]["nameserver"][0].as_str(),
            Some("https://dns.alidns.com/dns-query")
        );
        assert_eq!(
            parsed["dns"]["fallback"][0].as_str(),
            Some("https://dns.cloudflare.com/dns-query")
        );
        assert_eq!(parsed["dns"]["fallback-filter"]["geoip"].as_bool(), Some(true));

        // When disabled, subscription's own DNS stays untouched
        settings.dns_override.enable = false;
        let merged_sub = build_runtime_config(sub_yaml, &settings).unwrap();
        let parsed_sub: Value = serde_yaml_ng::from_str(&merged_sub).unwrap();
        assert_eq!(parsed_sub["dns"]["enhanced-mode"].as_str(), Some("redir-host"));
        assert_eq!(parsed_sub["dns"]["nameserver"][0].as_str(), Some("8.8.8.8"));
    }
}
