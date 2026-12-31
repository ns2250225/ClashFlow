use anyhow::{Context, Result, anyhow};
use mihomo_common::{CustomRule, CustomRuleType};
use serde::Deserialize;
use std::path::Path;

#[derive(Debug, Deserialize)]
struct JsonRuleWrapper {
    rules: Vec<CustomRule>,
}

/// Export custom rules to YAML, JSON, or plain Clash rules text based on file extension.
pub fn export_rules_to_file(path: &Path, rules: &[CustomRule]) -> Result<()> {
    let ext = path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("yaml")
        .to_ascii_lowercase();
    let content = export_custom_rules_to_string(rules, &ext)?;
    std::fs::write(path, content)
        .with_context(|| format!("写入规则导出文件失败: {}", path.display()))?;
    Ok(())
}

pub fn export_custom_rules_to_string(rules: &[CustomRule], ext: &str) -> Result<String> {
    match ext.to_ascii_lowercase().as_str() {
        "json" => serde_json::to_string_pretty(rules).context("序列化 JSON 规则失败"),
        "txt" | "list" => {
            let mut out = String::from("# Mihomo Flow 自定义分流规则\n");
            for rule in rules {
                if rule.enabled {
                    out.push_str(&rule.to_mihomo_rule_line());
                    out.push('\n');
                } else {
                    out.push_str("# [已停用] ");
                    out.push_str(&rule.to_mihomo_rule_line());
                    out.push('\n');
                }
            }
            Ok(out)
        }
        _ => {
            let mut out = String::from("# Mihomo Flow 自定义分流规则 (兼容 Clash / Mihomo YAML)\nrules:\n");
            if rules.is_empty() {
                out.push_str("  # 暂无自定义规则\n");
            }
            for rule in rules {
                let line = rule.to_mihomo_rule_line();
                if rule.enabled {
                    out.push_str(&format!("  - {}\n", yaml_escape_if_needed(&line)));
                } else {
                    out.push_str(&format!("  # [已停用] {line}\n"));
                }
            }
            Ok(out)
        }
    }
}

fn yaml_escape_if_needed(s: &str) -> String {
    if s.contains(':') || s.contains('#') || s.contains('"') || s.contains('\'') {
        format!("\"{}\"", s.replace('"', "\\\""))
    } else {
        s.to_string()
    }
}

/// Import custom rules from a YAML, JSON, or plain text rules file.
pub fn import_rules_from_file(path: &Path, default_target: &str) -> Result<Vec<CustomRule>> {
    let raw = std::fs::read_to_string(path)
        .with_context(|| format!("读取规则文件失败: {}", path.display()))?;
    parse_custom_rules(&raw, default_target)
}

/// Parse custom rules from JSON (`Vec<CustomRule>` / `{"rules": [...]}`),
/// Clash/Mihomo YAML (`rules:` / `payload:` / top-level list), or plain text line list.
pub fn parse_custom_rules(raw: &str, default_target: &str) -> Result<Vec<CustomRule>> {
    let trimmed = raw.trim().trim_start_matches('\u{feff}');
    if trimmed.is_empty() {
        return Err(anyhow!("导入内容为空"));
    }

    // 1. Try JSON array or wrapped JSON object
    if trimmed.starts_with('[') {
        if let Ok(mut rules) = serde_json::from_str::<Vec<CustomRule>>(trimmed) {
            for r in &mut rules {
                if r.id.trim().is_empty() {
                    r.id = uuid::Uuid::new_v4().simple().to_string();
                }
                r.payload = r.payload.trim().to_string();
                r.target = r.target.trim().to_string();
            }
            rules.retain(|r| !r.payload.is_empty() && !r.target.is_empty());
            if !rules.is_empty() {
                return Ok(rules);
            }
        }
    } else if trimmed.starts_with('{') {
        if let Ok(wrapper) = serde_json::from_str::<JsonRuleWrapper>(trimmed) {
            let mut rules = wrapper.rules;
            for r in &mut rules {
                if r.id.trim().is_empty() {
                    r.id = uuid::Uuid::new_v4().simple().to_string();
                }
            }
            rules.retain(|r| !r.payload.trim().is_empty() && !r.target.trim().is_empty());
            if !rules.is_empty() {
                return Ok(rules);
            }
        }
    }

    // 2. Parse line-by-line (handles YAML `rules:` / `payload:`, plain `.txt`, and `# [已停用]` comments!)
    let mut parsed = Vec::new();
    for raw_line in trimmed.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        // Preserve disabled rules exported by Mihomo Flow
        if let Some(rest) = line
            .strip_prefix("# [已停用]")
            .or_else(|| line.strip_prefix("# [disabled]"))
        {
            if let Some(mut rule) = parse_rule_line(rest.trim(), default_target) {
                rule.enabled = false;
                parsed.push(rule);
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }
        // Skip YAML section headers like `rules:` or `payload:`
        if line.eq_ignore_ascii_case("rules:") || line.eq_ignore_ascii_case("payload:") {
            continue;
        }

        let cleaned = line
            .strip_prefix('-')
            .map(|s| s.trim())
            .unwrap_or(line)
            .trim_matches('"')
            .trim_matches('\'')
            .trim();

        if let Some(rule) = parse_rule_line(cleaned, default_target) {
            parsed.push(rule);
        }
    }

    if parsed.is_empty() {
        return Err(anyhow!(
            "未识别到有效的自定义规则（支持 DOMAIN-SUFFIX / DOMAIN / DOMAIN-KEYWORD / IP-CIDR / PROCESS-NAME）"
        ));
    }
    Ok(parsed)
}

fn parse_rule_line(line: &str, default_target: &str) -> Option<CustomRule> {
    let clean = line.trim().trim_matches('"').trim_matches('\'');
    let parts: Vec<&str> = clean.split(',').map(|s| s.trim()).collect();
    if parts.len() < 2 {
        return None;
    }

    let rule_type = match parts[0].to_ascii_uppercase().as_str() {
        "DOMAIN-SUFFIX" => CustomRuleType::DomainSuffix,
        "DOMAIN" => CustomRuleType::Domain,
        "DOMAIN-KEYWORD" => CustomRuleType::DomainKeyword,
        "IP-CIDR" | "IP-CIDR6" => CustomRuleType::IpCidr,
        "PROCESS-NAME" => CustomRuleType::ProcessName,
        _ => return None,
    };

    let payload = parts[1].trim();
    if payload.is_empty() {
        return None;
    }

    let target = parts
        .get(2)
        .copied()
        .filter(|t| !t.is_empty() && !t.eq_ignore_ascii_case("no-resolve"))
        .unwrap_or(if default_target.trim().is_empty() {
            "DIRECT"
        } else {
            default_target.trim()
        });

    Some(CustomRule {
        id: uuid::Uuid::new_v4().simple().to_string(),
        enabled: true,
        rule_type,
        payload: payload.to_string(),
        target: target.to_string(),
    })
}

/// Merge newly imported rules into an existing list, skipping exact `(rule_type, payload, target)` duplicates.
/// Returns `(added_count, skipped_count)`.
pub fn merge_custom_rules(existing: &mut Vec<CustomRule>, incoming: Vec<CustomRule>) -> (usize, usize) {
    let mut added = 0usize;
    let mut skipped = 0usize;

    for rule in incoming {
        let dup = existing.iter().any(|e| {
            e.rule_type == rule.rule_type
                && e.payload.eq_ignore_ascii_case(&rule.payload)
                && e.target.eq_ignore_ascii_case(&rule.target)
        });
        if dup {
            skipped += 1;
        } else {
            existing.push(rule);
            added += 1;
        }
    }
    (added, skipped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn yaml_export_and_import_round_trip() {
        let rules = vec![
            CustomRule {
                id: "1".into(),
                enabled: true,
                rule_type: CustomRuleType::DomainSuffix,
                payload: "openai.com".into(),
                target: "节点选择".into(),
            },
            CustomRule {
                id: "2".into(),
                enabled: false,
                rule_type: CustomRuleType::IpCidr,
                payload: "192.168.1.0/24".into(),
                target: "DIRECT".into(),
            },
            CustomRule {
                id: "3".into(),
                enabled: true,
                rule_type: CustomRuleType::ProcessName,
                payload: "steam.exe".into(),
                target: "DIRECT".into(),
            },
        ];

        let yaml = export_custom_rules_to_string(&rules, "yaml").unwrap();
        let parsed = parse_custom_rules(&yaml, "DIRECT").unwrap();
        assert_eq!(parsed.len(), 3);
        assert!(parsed[0].enabled);
        assert_eq!(parsed[0].payload, "openai.com");
        assert_eq!(parsed[0].target, "节点选择");
        assert!(!parsed[1].enabled);
        assert_eq!(parsed[1].rule_type, CustomRuleType::IpCidr);
        assert_eq!(parsed[1].payload, "192.168.1.0/24");
        assert_eq!(parsed[2].rule_type, CustomRuleType::ProcessName);
    }

    #[test]
    fn json_export_and_import_round_trip() {
        let rules = vec![CustomRule {
            id: "a".into(),
            enabled: true,
            rule_type: CustomRuleType::DomainKeyword,
            payload: "claude".into(),
            target: "CFPilot".into(),
        }];
        let json = export_custom_rules_to_string(&rules, "json").unwrap();
        let parsed = parse_custom_rules(&json, "DIRECT").unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].rule_type, CustomRuleType::DomainKeyword);
        assert_eq!(parsed[0].payload, "claude");
        assert_eq!(parsed[0].target, "CFPilot");
    }

    #[test]
    fn parses_rule_provider_payload_and_deduplicates() {
        let raw = r#"
payload:
  - 'DOMAIN-SUFFIX,github.com'
  - 'DOMAIN,api.openai.com,CFPilot'
  - 'IP-CIDR,10.0.0.0/8,DIRECT,no-resolve'
"#;
        let imported = parse_custom_rules(raw, "优选IPv4").unwrap();
        assert_eq!(imported.len(), 3);
        assert_eq!(imported[0].target, "优选IPv4");
        assert_eq!(imported[1].target, "CFPilot");

        let mut existing = vec![imported[0].clone()];
        let (added, skipped) = merge_custom_rules(&mut existing, imported);
        assert_eq!(added, 2);
        assert_eq!(skipped, 1);
        assert_eq!(existing.len(), 3);
    }
}
