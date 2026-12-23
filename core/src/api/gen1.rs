use crate::Result;
use crate::error::{self, Error};
use crate::model::{DeviceInfo, DeviceStatus, PowerReading, SwitchStatus};

use super::{FirmwareInfo, RestoreReport, SwitchResult};

pub struct Gen1Device {
    info: DeviceInfo,
    base_host: String,
    client: reqwest::Client,
    password: Option<String>,
}

impl Gen1Device {
    pub fn new(info: DeviceInfo, client: reqwest::Client, password: Option<String>) -> Self {
        let base_host = info.ip.to_string();
        Self::new_with_host(info, base_host, client, password)
    }

    /// Build a `Gen1Device` addressed by an explicit `host[:port]` string
    /// rather than `info.ip`, so a device that isn't reachable on the
    /// default port (or that must be reached by a test harness on an
    /// ephemeral loopback port) can still be targeted.
    pub fn new_with_host(
        info: DeviceInfo,
        base_host: String,
        client: reqwest::Client,
        password: Option<String>,
    ) -> Self {
        Self {
            info,
            base_host,
            client,
            password,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("http://{}{path}", self.base_host)
    }

    async fn get_json(&self, path: &str) -> Result<serde_json::Value> {
        self.get_json_with(path, &[]).await
    }

    /// Request `path` with `query` appended, percent-encoded. Anything that
    /// did not come from this module belongs in `query`, never in `path`.
    async fn get_json_with(&self, path: &str, query: &[(&str, &str)]) -> Result<serde_json::Value> {
        let url = self.url(path);
        let mut req = self.client.get(&url).query(query);
        if let Some(ref password) = self.password {
            req = req.basic_auth("admin", Some(password));
        }
        let resp = req.send().await?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(error::status_error(status, &url, &body));
        }

        Ok(resp.json().await?)
    }

    pub fn info(&self) -> &DeviceInfo {
        &self.info
    }

    pub async fn status(&self) -> Result<DeviceStatus> {
        let status = self.get_json("/status").await?;
        Ok(DeviceStatus::from_gen1(&status))
    }

    pub async fn switch_status(&self, id: u8) -> Result<SwitchStatus> {
        let status = self.get_json("/status").await?;

        let relays = status
            .get("relays")
            .and_then(|v| v.as_array())
            .ok_or_else(|| Error::Parse {
                message: "no relays in status".to_string(),
            })?;

        let relay = relays.get(id as usize).ok_or_else(|| Error::Parse {
            message: format!("relay {id} not found"),
        })?;

        let meter = status
            .get("meters")
            .and_then(|v| v.as_array())
            .and_then(|m| m.get(id as usize));

        Ok(SwitchStatus::from_gen1_relay_json(id, relay, meter))
    }

    pub async fn switch_set(&self, id: u8, on: bool) -> Result<SwitchResult> {
        // The reply describes the relay after the command, so the previous
        // state has to be read first. A failed read does not stop the command.
        let was_on = self
            .get_json(&format!("/relay/{id}"))
            .await
            .ok()
            .and_then(|relay| relay.get("ison")?.as_bool());

        let turn = if on { "on" } else { "off" };
        self.get_json(&format!("/relay/{id}?turn={turn}")).await?;

        Ok(SwitchResult { was_on })
    }

    pub async fn switch_toggle(&self, id: u8) -> Result<SwitchResult> {
        let resp = self.get_json(&format!("/relay/{id}?turn=toggle")).await?;

        // `ison` is the state after the toggle.
        let was_on = resp.get("ison").and_then(|v| v.as_bool()).map(|on| !on);

        Ok(SwitchResult { was_on })
    }

    pub async fn power(&self, id: u8) -> Result<PowerReading> {
        let status = self.get_json("/status").await?;

        let meter = status
            .get("meters")
            .and_then(|v| v.as_array())
            .and_then(|m| m.get(id as usize))
            .ok_or_else(|| Error::Parse {
                message: format!("meter {id} not found"),
            })?;

        let power = meter.get("power").and_then(|v| v.as_f64()).unwrap_or(0.0);
        let total = meter.get("total").and_then(|v| v.as_f64()).unwrap_or(0.0);

        let voltage = status.get("voltage").and_then(|v| v.as_f64());

        Ok(PowerReading {
            id,
            power_watts: power,
            voltage,
            current: None,
            total_energy_wh: total,
        })
    }

    pub async fn firmware_check(&self) -> Result<FirmwareInfo> {
        let status = self.get_json("/status").await?;

        let update = status.get("update").ok_or_else(|| Error::Parse {
            message: "no update info in status".to_string(),
        })?;

        let has_update = update
            .get("has_update")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);

        let current = update
            .get("old_version")
            .and_then(|v| v.as_str())
            .unwrap_or("unknown")
            .to_string();

        let stable = update
            .get("new_version")
            .and_then(|v| v.as_str())
            .map(String::from);

        let beta = update
            .get("beta_version")
            .and_then(|v| v.as_str())
            .map(String::from);

        Ok(FirmwareInfo {
            current_version: current,
            has_update,
            stable_version: stable,
            beta_version: beta,
        })
    }

    pub async fn config_get(&self) -> Result<serde_json::Value> {
        self.get_json("/settings").await
    }

    pub async fn reboot(&self) -> Result<()> {
        self.get_json("/reboot").await?;
        Ok(())
    }

    pub async fn firmware_update(&self) -> Result<()> {
        self.get_json("/ota?update=true").await?;
        Ok(())
    }

    /// Flash the firmware image at `url`.
    pub async fn firmware_update_from_url(&self, url: &str) -> Result<()> {
        self.get_json_with("/ota", &[("url", url)]).await?;
        Ok(())
    }

    pub async fn config_set(&self, key: &str, value: &str) -> Result<serde_json::Value> {
        let param = match key {
            "name" => ("name", value),
            "eco_mode" => ("eco_mode_enabled", value),
            "led_status_disable" => ("led_status_disable", value),
            _ => {
                return Err(Error::Unsupported {
                    message: format!(
                        "unknown config key '{key}'. Supported keys: name, eco_mode, led_status_disable"
                    ),
                });
            }
        };
        self.get_json_with("/settings", &[param]).await
    }

    pub async fn schedule_list(&self) -> Result<serde_json::Value> {
        Err(Error::Unsupported {
            message: "schedules are not supported on Gen1 devices".to_string(),
        })
    }

    pub async fn webhook_list(&self) -> Result<serde_json::Value> {
        let settings = self.get_json("/settings").await?;
        Ok(settings
            .get("actions")
            .cloned()
            .unwrap_or(serde_json::json!({})))
    }

    pub async fn config_restore(&self, config: &serde_json::Value) -> Result<RestoreReport> {
        // For Gen1, restore only safe top-level settings
        // Skip network/WiFi/MQTT/cloud settings
        const SKIP_KEYS: &[&str] = &[
            "wifi_ap",
            "wifi_sta",
            "wifi_sta1",
            "mqtt",
            "coiot",
            "sntp",
            "login",
            "ap_roaming",
        ];
        // Per-output and per-input settings, which live under their own
        // endpoints.
        const NESTED_KEYS: &[&str] = &[
            "relays",
            "rollers",
            "lights",
            "meters",
            "emeters",
            "inputs",
            "thermostats",
        ];

        let obj = config.as_object().ok_or_else(|| Error::Parse {
            message: "config must be a JSON object".to_string(),
        })?;

        let mut report = RestoreReport::default();
        let mut params = Vec::new();
        for (key, value) in obj {
            if SKIP_KEYS.contains(&key.as_str()) {
                continue;
            }

            // Only restore simple scalar values via /settings?key=value
            match value {
                serde_json::Value::String(s) => params.push((key.as_str(), s.clone())),
                serde_json::Value::Bool(b) => params.push((key.as_str(), b.to_string())),
                serde_json::Value::Number(n) => params.push((key.as_str(), n.to_string())),
                _ => {
                    if NESTED_KEYS.contains(&key.as_str()) {
                        report.not_restored.push(key.clone());
                    }
                }
            }
        }

        if !params.is_empty() {
            let query: Vec<(&str, &str)> = params
                .iter()
                .map(|(key, value)| (*key, value.as_str()))
                .collect();
            self.get_json_with("/settings", &query).await?;
            report.restored.push("settings".to_string());
        }

        Ok(report)
    }

    pub async fn set_name(&self, name: &str) -> Result<()> {
        self.get_json_with("/settings", &[("name", name)]).await?;
        Ok(())
    }
}
