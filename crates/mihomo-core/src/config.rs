use anyhow::{Context, Result, anyhow};
use mihomo_common::AppSettings;
use serde_yaml_ng::{Mapping, Value};

/// Built-in minimal valid Mihomo starter profile used before the user imports a subscription.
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

    // Configure TUN block
    let mut tun_map = root
        .get(Value::from("tun"))
        .and_then(|v| v.as_mapping())
        .cloned()
        .unwrap_or_default();

    set_key(&mut tun_map, "enable", Value::from(settings.tun_mode));
    if settings.tun_mode {
        set_key(&mut tun_map, "stack", Value::from(settings.tun_stack.clone()));
        set_key(&mut tun_map, "auto-route", Value::from(true));
        set_key(&mut tun_map, "auto-detect-interface", Value::from(true));
        set_key(&mut tun_map, "strict-route", Value::from(true));
        if !tun_map.contains_key(Value::from("mtu")) {
            set_key(&mut tun_map, "mtu", Value::from(9000u64));
        }
        set_key(
            &mut tun_map,
            "dns-hijack",
            Value::Sequence(vec![Value::from("any:53"), Value::from("tcp://any:53")]),
        );

        // Mihomo TUN requires DNS to be enabled so DNS hijack resolves domains properly
        ensure_dns_for_tun(root);
    }
    set_key(root, "tun", Value::Mapping(tun_map));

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

fn set_key(map: &mut Mapping, key: &str, value: Value) {
    map.insert(Value::from(key), value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use mihomo_common::ProxyMode;

    #[test]
    fn runtime_config_injects_tun_and_dns() {
        let mut settings = AppSettings::default();
        settings.mixed_port = 7891;
        settings.proxy_mode = ProxyMode::Global;
        settings.tun_mode = true;
        settings.custom_rules.push(mihomo_common::CustomRule {
            id: "r1".to_string(),
            enabled: true,
            rule_type: mihomo_common::CustomRuleType::DomainSuffix,
            payload: "openai.com".to_string(),
            target: "节点选择".to_string(),
        });

        let merged = build_runtime_config("proxies: []\nrules:\n  - MATCH,DIRECT\n", &settings)
            .expect("merge should succeed");
        let parsed: Value = serde_yaml_ng::from_str(&merged).unwrap();
        assert_eq!(parsed["mixed-port"].as_u64(), Some(7891));
        assert_eq!(parsed["mode"].as_str(), Some("global"));
        assert_eq!(parsed["tun"]["enable"].as_bool(), Some(true));
        assert_eq!(parsed["dns"]["enable"].as_bool(), Some(true));
        assert_eq!(
            parsed["rules"][0].as_str(),
            Some("DOMAIN-SUFFIX,openai.com,节点选择")
        );
        assert_eq!(parsed["rules"][1].as_str(), Some("MATCH,DIRECT"));
    }
}
