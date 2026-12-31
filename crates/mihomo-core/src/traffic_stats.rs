use anyhow::Result;
use chrono::{Duration, Local, NaiveDate};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct TrafficBucket {
    pub up_bytes: u64,
    pub down_bytes: u64,
}

impl TrafficBucket {
    pub fn total(&self) -> u64 {
        self.up_bytes.saturating_add(self.down_bytes)
    }

    pub fn add(&mut self, up: u64, down: u64) {
        self.up_bytes = self.up_bytes.saturating_add(up);
        self.down_bytes = self.down_bytes.saturating_add(down);
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SubTrafficRecord {
    pub id: String,
    pub name: String,
    pub total: TrafficBucket,
    #[serde(default)]
    pub daily: BTreeMap<String, TrafficBucket>,
}

#[derive(Debug, Clone)]
pub struct DailyTrafficPoint {
    pub date: String,
    pub short_label: String,
    pub up_bytes: u64,
    pub down_bytes: u64,
}

impl DailyTrafficPoint {
    pub fn total(&self) -> u64 {
        self.up_bytes.saturating_add(self.down_bytes)
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedTrafficData {
    #[serde(default)]
    daily: BTreeMap<String, TrafficBucket>,
    #[serde(default)]
    by_subscription: HashMap<String, SubTrafficRecord>,
}

#[derive(Debug, Clone)]
pub struct TrafficStatsStore {
    file_path: PathBuf,
    data: PersistedTrafficData,
    dirty: bool,
}

impl TrafficStatsStore {
    pub fn load(file_path: PathBuf) -> Self {
        let data = if file_path.is_file() {
            std::fs::read_to_string(&file_path)
                .ok()
                .and_then(|raw| serde_json::from_str::<PersistedTrafficData>(&raw).ok())
                .unwrap_or_default()
        } else {
            PersistedTrafficData::default()
        };
        let mut store = Self {
            file_path,
            data,
            dirty: false,
        };
        store.prune_old_days(90);
        store
    }

    pub fn save_if_dirty(&mut self) -> Result<()> {
        if !self.dirty {
            return Ok(());
        }
        self.save()
    }

    pub fn save(&mut self) -> Result<()> {
        if let Some(parent) = self.file_path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let json = serde_json::to_string_pretty(&self.data)?;
        std::fs::write(&self.file_path, json)?;
        self.dirty = false;
        Ok(())
    }

    pub fn record_tick(&mut self, sub_id: &str, sub_name: &str, up_bytes: u64, down_bytes: u64) {
        if up_bytes == 0 && down_bytes == 0 {
            return;
        }
        let today = today_key();
        self.record_for_date(&today, sub_id, sub_name, up_bytes, down_bytes);
    }

    pub fn record_for_date(
        &mut self,
        date_key: &str,
        sub_id: &str,
        sub_name: &str,
        up_bytes: u64,
        down_bytes: u64,
    ) {
        self.data
            .daily
            .entry(date_key.to_string())
            .or_default()
            .add(up_bytes, down_bytes);

        let rec = self
            .data
            .by_subscription
            .entry(sub_id.to_string())
            .or_insert_with(|| SubTrafficRecord {
                id: sub_id.to_string(),
                name: sub_name.to_string(),
                total: TrafficBucket::default(),
                daily: BTreeMap::new(),
            });
        rec.name = sub_name.to_string();
        rec.total.add(up_bytes, down_bytes);
        rec.daily
            .entry(date_key.to_string())
            .or_default()
            .add(up_bytes, down_bytes);
        self.dirty = true;
    }

    pub fn today_usage(&self) -> TrafficBucket {
        let today = today_key();
        self.data.daily.get(&today).copied().unwrap_or_default()
    }

    pub fn current_month_usage(&self) -> TrafficBucket {
        let prefix = current_month_prefix();
        let mut sum = TrafficBucket::default();
        for (date, bucket) in &self.data.daily {
            if date.starts_with(&prefix) {
                sum.add(bucket.up_bytes, bucket.down_bytes);
            }
        }
        sum
    }

    pub fn last_30_days(&self) -> Vec<DailyTrafficPoint> {
        let today = Local::now().date_naive();
        let mut points = Vec::with_capacity(30);
        for offset in (0..30).rev() {
            let day = today - Duration::days(offset);
            let key = day.format("%Y-%m-%d").to_string();
            let short_label = day.format("%m/%d").to_string();
            let bucket = self.data.daily.get(&key).copied().unwrap_or_default();
            points.push(DailyTrafficPoint {
                date: key,
                short_label,
                up_bytes: bucket.up_bytes,
                down_bytes: bucket.down_bytes,
            });
        }
        points
    }

    pub fn last_30_days_total(&self) -> TrafficBucket {
        let mut sum = TrafficBucket::default();
        for pt in self.last_30_days() {
            sum.add(pt.up_bytes, pt.down_bytes);
        }
        sum
    }

    pub fn subscription_usage(&self, sub_id: &str) -> (TrafficBucket, TrafficBucket, TrafficBucket) {
        let Some(rec) = self.data.by_subscription.get(sub_id) else {
            return (
                TrafficBucket::default(),
                TrafficBucket::default(),
                TrafficBucket::default(),
            );
        };
        let today = today_key();
        let month_prefix = current_month_prefix();
        let today_b = rec.daily.get(&today).copied().unwrap_or_default();
        let mut month_b = TrafficBucket::default();
        for (d, b) in &rec.daily {
            if d.starts_with(&month_prefix) {
                month_b.add(b.up_bytes, b.down_bytes);
            }
        }
        (today_b, month_b, rec.total)
    }

    pub fn all_subscription_records(&self) -> Vec<&SubTrafficRecord> {
        let mut list: Vec<&SubTrafficRecord> = self.data.by_subscription.values().collect();
        list.sort_by(|a, b| b.total.total().cmp(&a.total.total()));
        list
    }

    pub fn reset(&mut self) -> Result<()> {
        self.data = PersistedTrafficData::default();
        self.dirty = true;
        self.save()
    }

    pub fn file_path(&self) -> &Path {
        &self.file_path
    }

    fn prune_old_days(&mut self, keep_days: i64) {
        let cutoff = Local::now().date_naive() - Duration::days(keep_days);
        let cutoff_str = cutoff.format("%Y-%m-%d").to_string();
        self.data.daily.retain(|k, _| k.as_str() >= cutoff_str.as_str());
        for rec in self.data.by_subscription.values_mut() {
            rec.daily.retain(|k, _| k.as_str() >= cutoff_str.as_str());
        }
    }
}

fn today_key() -> String {
    Local::now().format("%Y-%m-%d").to_string()
}

fn current_month_prefix() -> String {
    let now: NaiveDate = Local::now().date_naive();
    now.format("%Y-%m-").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aggregates_today_month_and_per_subscription() {
        let tmp = std::env::temp_dir().join("mihomo_flow_traffic_test.json");
        let _ = std::fs::remove_file(&tmp);

        let mut store = TrafficStatsStore::load(tmp.clone());
        let today = today_key();
        store.record_for_date(&today, "sub-1", "专线A", 1000, 4000);
        store.record_for_date(&today, "sub-2", "专线B", 500, 1500);

        assert_eq!(store.today_usage().total(), 7000);
        assert_eq!(store.current_month_usage().total(), 7000);
        assert_eq!(store.last_30_days().len(), 30);
        assert_eq!(store.last_30_days().last().unwrap().total(), 7000);

        let (sub1_today, sub1_month, sub1_total) = store.subscription_usage("sub-1");
        assert_eq!(sub1_today.total(), 5000);
        assert_eq!(sub1_month.total(), 5000);
        assert_eq!(sub1_total.total(), 5000);

        store.save().unwrap();
        let reloaded = TrafficStatsStore::load(tmp.clone());
        assert_eq!(reloaded.today_usage().total(), 7000);
        let _ = std::fs::remove_file(&tmp);
    }
}
