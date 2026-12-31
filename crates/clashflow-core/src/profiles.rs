use crate::config::DEFAULT_STARTER_YAML;
use anyhow::{Context, Result, anyhow};
use chrono::Utc;
use clashflow_common::{AppPaths, AppSettings, PersistedState, Subscription, SubscriptionType};
use std::path::Path;
use std::time::Duration;

#[derive(Debug, Clone)]
pub struct ProfileStore {
    pub paths: AppPaths,
    pub state: PersistedState,
}

impl ProfileStore {
    pub fn load() -> Result<Self> {
        let paths = AppPaths::resolve()?;
        let state_existed = paths.state_file.is_file();
        let mut state: PersistedState = if state_existed {
            let raw = std::fs::read_to_string(&paths.state_file)?;
            serde_json::from_str(&raw).unwrap_or_default()
        } else {
            PersistedState::default()
        };

        // Seed starter local profile ONLY on first-ever launch (never resurrect after user deletes it)
        if !state_existed && !state.initialized && state.subscriptions.is_empty() {
            let starter_id = "local-default".to_string();
            let file_name = format!("{starter_id}.yaml");
            let starter_path = paths.profile_path(&file_name);
            if !starter_path.is_file() {
                std::fs::write(&starter_path, DEFAULT_STARTER_YAML)?;
            }
            state.subscriptions.push(Subscription {
                id: starter_id.clone(),
                name: "默认本地配置".to_string(),
                url: None,
                file_name,
                sub_type: SubscriptionType::Local,
                used_bytes: 0,
                total_bytes: 0,
                expire_timestamp: None,
                updated_at: Utc::now(),
            });
            state.settings.active_profile_id = Some(starter_id);
        }
        state.initialized = true;

        if state.settings.active_profile_id.is_none()
            || !state
                .subscriptions
                .iter()
                .any(|s| Some(s.id.as_str()) == state.settings.active_profile_id.as_deref())
        {
            state.settings.active_profile_id =
                state.subscriptions.first().map(|s| s.id.clone());
        }

        let store = Self { paths, state };
        store.save()?;
        Ok(store)
    }

    pub fn save(&self) -> Result<()> {
        let json = serde_json::to_string_pretty(&self.state)?;
        std::fs::write(&self.paths.state_file, json)?;
        Ok(())
    }

    pub fn settings(&self) -> &AppSettings {
        &self.state.settings
    }

    pub fn settings_mut(&mut self) -> &mut AppSettings {
        &mut self.state.settings
    }

    pub fn subscriptions(&self) -> &[Subscription] {
        &self.state.subscriptions
    }

    pub fn active_subscription(&self) -> Option<&Subscription> {
        let id = self.state.settings.active_profile_id.as_deref()?;
        self.state.subscriptions.iter().find(|s| s.id == id)
    }

    pub fn read_active_profile_yaml(&self) -> Result<String> {
        if let Some(sub) = self.active_subscription() {
            let path = self.paths.profile_path(&sub.file_name);
            if path.is_file() {
                return std::fs::read_to_string(&path)
                    .with_context(|| format!("读取订阅文件失败: {}", path.display()));
            }
        }
        Ok(DEFAULT_STARTER_YAML.to_string())
    }

    pub fn select_subscription(&mut self, id: &str) -> Result<()> {
        if !self.state.subscriptions.iter().any(|s| s.id == id) {
            return Err(anyhow!("找不到指定订阅: {id}"));
        }
        self.state.settings.active_profile_id = Some(id.to_string());
        self.save()
    }

    pub fn delete_subscription(&mut self, id: &str) -> Result<String> {
        let pos = self
            .state
            .subscriptions
            .iter()
            .position(|s| s.id == id)
            .ok_or_else(|| anyhow!("找不到要删除的订阅配置"))?;

        let removed = self.state.subscriptions.remove(pos);
        let _ = std::fs::remove_file(self.paths.profile_path(&removed.file_name));
        if self.state.settings.active_profile_id.as_deref() == Some(id) {
            self.state.settings.active_profile_id =
                self.state.subscriptions.first().map(|s| s.id.clone());
        }
        self.save()?;
        Ok(removed.name)
    }

    pub fn import_local_file(&mut self, name: String, source_path: &Path) -> Result<Subscription> {
        let raw = std::fs::read_to_string(source_path)
            .with_context(|| format!("无法读取本地 YAML 文件: {}", source_path.display()))?;
        validate_yaml(&raw)?;

        let id = format!("sub-{}", uuid::Uuid::new_v4().simple());
        let file_name = format!("{id}.yaml");
        std::fs::write(self.paths.profile_path(&file_name), &raw)?;

        let sub = Subscription {
            id: id.clone(),
            name: if name.trim().is_empty() {
                source_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("本地配置")
                    .to_string()
            } else {
                name.trim().to_string()
            },
            url: None,
            file_name,
            sub_type: SubscriptionType::Local,
            used_bytes: 0,
            total_bytes: 0,
            expire_timestamp: None,
            updated_at: Utc::now(),
        };

        self.state.subscriptions.insert(0, sub.clone());
        self.state.settings.active_profile_id = Some(id);
        self.save()?;
        Ok(sub)
    }

    pub fn add_fetched_remote_subscription(
        &mut self,
        name: String,
        url: String,
        fetched: FetchedSubscription,
    ) -> Result<Subscription> {
        let id = format!("sub-{}", uuid::Uuid::new_v4().simple());
        let file_name = format!("{id}.yaml");
        std::fs::write(self.paths.profile_path(&file_name), &fetched.yaml)?;

        let sub = Subscription {
            id: id.clone(),
            name: name.trim().to_string(),
            url: Some(url),
            file_name,
            sub_type: SubscriptionType::Remote,
            used_bytes: fetched.used_bytes,
            total_bytes: fetched.total_bytes,
            expire_timestamp: fetched.expire_timestamp,
            updated_at: Utc::now(),
        };

        self.state.subscriptions.insert(0, sub.clone());
        self.state.settings.active_profile_id = Some(id);
        self.save()?;
        Ok(sub)
    }

    pub fn update_remote_subscription_content(
        &mut self,
        id: &str,
        fetched: FetchedSubscription,
    ) -> Result<Subscription> {
        let sub = self
            .state
            .subscriptions
            .iter_mut()
            .find(|s| s.id == id)
            .ok_or_else(|| anyhow!("订阅不存在: {id}"))?;

        let path = self.paths.profile_path(&sub.file_name);
        std::fs::write(&path, &fetched.yaml)?;
        sub.used_bytes = fetched.used_bytes;
        sub.total_bytes = fetched.total_bytes;
        sub.expire_timestamp = fetched.expire_timestamp;
        sub.updated_at = Utc::now();

        let updated = sub.clone();
        self.save()?;
        Ok(updated)
    }
}

#[derive(Debug, Clone)]
pub struct FetchedSubscription {
    pub yaml: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
    pub expire_timestamp: Option<i64>,
}

/// Download a remote Clash/Mihomo subscription URL and parse `Subscription-Userinfo`.
pub async fn fetch_remote_subscription(url: &str) -> Result<FetchedSubscription> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(25))
        .user_agent("clash.meta/v1.19 meow-rs/0.34.1 ClashFlow/0.1.0")
        .build()?;

    let resp = client
        .get(url)
        .send()
        .await
        .with_context(|| format!("请求订阅链接失败: {url}"))?;

    if !resp.status().is_success() {
        return Err(anyhow!("订阅服务器返回 HTTP {}", resp.status()));
    }

    let userinfo = resp
        .headers()
        .get("subscription-userinfo")
        .and_then(|v| v.to_str().ok())
        .map(parse_subscription_userinfo)
        .unwrap_or_default();

    let body = resp.text().await.context("读取订阅响应正文失败")?;
    validate_yaml(&body)?;

    Ok(FetchedSubscription {
        yaml: body,
        used_bytes: userinfo.upload.saturating_add(userinfo.download),
        total_bytes: userinfo.total,
        expire_timestamp: userinfo.expire,
    })
}

fn validate_yaml(raw: &str) -> Result<()> {
    let val: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(raw).context("订阅内容不是有效的 Clash / Mihomo YAML 配置")?;
    if !val.is_mapping() {
        return Err(anyhow!("订阅 YAML 格式不正确（根节点不是对象）"));
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct SubscriptionUserInfo {
    pub upload: u64,
    pub download: u64,
    pub total: u64,
    pub expire: Option<i64>,
}

/// Parse standard Clash `Subscription-Userinfo` header:
/// `upload=12345; download=67890; total=536870912000; expire=1799999999`
pub fn parse_subscription_userinfo(header: &str) -> SubscriptionUserInfo {
    let mut info = SubscriptionUserInfo::default();
    for part in header.split(';') {
        let mut kv = part.trim().splitn(2, '=');
        let Some(k) = kv.next() else { continue };
        let Some(v) = kv.next() else { continue };
        let k = k.trim().to_ascii_lowercase();
        let v = v.trim();
        match k.as_str() {
            "upload" => info.upload = v.parse().unwrap_or(0),
            "download" => info.download = v.parse().unwrap_or(0),
            "total" => info.total = v.parse().unwrap_or(0),
            "expire" => info.expire = v.parse().ok(),
            _ => {}
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_subscription_userinfo_header() {
        let info = parse_subscription_userinfo(
            "upload=1073741824; download=2147483648; total=536870912000; expire=1800000000",
        );
        assert_eq!(info.upload, 1073741824);
        assert_eq!(info.download, 2147483648);
        assert_eq!(info.total, 536870912000);
        assert_eq!(info.expire, Some(1800000000));
    }

    #[test]
    fn deletes_subscriptions_including_last_one() {
        let base = std::env::temp_dir().join(format!(
            "clashflow_del_test_{}",
            uuid::Uuid::new_v4().simple()
        ));
        let paths = AppPaths {
            profiles_dir: base.join("profiles"),
            runtime_dir: base.join("runtime"),
            logs_dir: base.join("logs"),
            state_file: base.join("state.json"),
            data_dir: base.clone(),
        };
        paths.ensure_dirs().unwrap();

        let yaml_path = paths.profile_path("s1.yaml");
        std::fs::write(&yaml_path, DEFAULT_STARTER_YAML).unwrap();

        let mut store = ProfileStore {
            paths,
            state: PersistedState {
                initialized: true,
                settings: AppSettings {
                    active_profile_id: Some("s1".to_string()),
                    ..Default::default()
                },
                subscriptions: vec![Subscription {
                    id: "s1".to_string(),
                    name: "测试订阅".to_string(),
                    url: Some("https://example.com/sub".to_string()),
                    file_name: "s1.yaml".to_string(),
                    sub_type: SubscriptionType::Remote,
                    used_bytes: 0,
                    total_bytes: 0,
                    expire_timestamp: None,
                    updated_at: Utc::now(),
                }],
            },
        };

        let removed_name = store.delete_subscription("s1").unwrap();
        assert_eq!(removed_name, "测试订阅");
        assert!(store.subscriptions().is_empty());
        assert!(store.settings().active_profile_id.is_none());
        assert!(!yaml_path.exists());
        // Fallback YAML still works cleanly when no subscriptions remain
        assert!(store.read_active_profile_yaml().unwrap().contains("DIRECT"));

        let _ = std::fs::remove_dir_all(&base);
    }
}
