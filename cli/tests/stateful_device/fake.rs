//! A fake LAN of Shelly devices that keeps what it is sent.
//!
//! It listens on loopback and acts as the HTTP proxy of the CLI under test, so
//! the real binary addresses devices by their documentation IPs on port 80 and
//! no request leaves the machine.
//!
//! Shapes follow the vendor's API documentation (shelly-api-docs.shelly.cloud,
//! Gen1 and Gen2 Switch, RGBW, Light, Sys and Shelly pages): `Switch.Set` and
//! `Switch.Toggle` answer `was_on`; `RGBW.*` and `Light.*` writes answer `null`;
//! `Light.Set` needs `on`, `brightness` or `offset`; `*.SetConfig` merges the
//! `config` object into the stored one; errors are `{"error": {code, message}}`.
//!
//! Not verified against hardware or stated by those pages:
//! - `/rpc/<Method>` accepts the bare params object as a POST body;
//! - `RGBW.Set` has the same "one of on or brightness" rule as `Light.Set`;
//! - unknown keys in a `SetConfig` `config` object leave the device unchanged;
//! - Gen1 `/relay/<id>?turn=` answers with the state after the command;
//! - Gen1 `/settings` ignores parameters it does not know.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex, MutexGuard};

use serde_json::{Value, json};

/// Stored state per device IP.
pub type Devices = BTreeMap<String, Value>;

#[derive(Default)]
struct Lan {
    devices: Devices,
    unknown: Vec<String>,
    requests: usize,
}

pub struct Fake {
    pub addr: SocketAddr,
    lan: Arc<Mutex<Lan>>,
}

impl Fake {
    pub fn start(devices: Devices) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let lan = Arc::new(Mutex::new(Lan {
            devices,
            unknown: Vec::new(),
            requests: 0,
        }));
        let shared = Arc::clone(&lan);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let lan = Arc::clone(&shared);
                std::thread::spawn(move || serve(stream, &lan));
            }
        });
        Self { addr, lan }
    }

    fn lan(&self) -> MutexGuard<'_, Lan> {
        self.lan.lock().unwrap()
    }

    pub fn device(&self, ip: &str) -> Value {
        self.lan().devices[ip].clone()
    }

    pub fn edit(&self, ip: &str, edit: impl FnOnce(&mut Value)) {
        edit(self.lan().devices.get_mut(ip).unwrap());
    }

    /// How many requests any device has received.
    pub fn requests(&self) -> usize {
        self.lan().requests
    }

    pub fn unknown_requests(&self) -> Vec<String> {
        self.lan().unknown.clone()
    }
}

fn serve(stream: TcpStream, lan: &Mutex<Lan>) {
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    let mut stream = stream;
    loop {
        let mut request_line = String::new();
        if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
            return;
        }
        let mut length = 0;
        loop {
            let mut header = String::new();
            if reader.read_line(&mut header).unwrap_or(0) == 0 {
                return;
            }
            let header = header.trim().to_ascii_lowercase();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
        }
        let mut body = vec![0; length];
        if reader.read_exact(&mut body).is_err() {
            return;
        }
        let params: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);

        let target = request_line.split_whitespace().nth(1).unwrap_or("");
        let (status, answer) = {
            let mut lan = lan.lock().unwrap();
            lan.requests += 1;
            let answer = target
                .strip_prefix("http://")
                .and_then(|rest| rest.split_once('/'))
                .and_then(|(host, path)| {
                    let (path, query) = path.split_once('?').unwrap_or((path, ""));
                    let device = lan.devices.get_mut(host)?;
                    if device["down"] == true {
                        Some(Err(()))
                    } else if device["gen"] == 1 {
                        gen1(device, path, query).map(Ok)
                    } else {
                        gen2(device, path, &params).map(Ok)
                    }
                });
            match answer {
                Some(Ok(answer)) => ("200 OK", answer.to_string()),
                Some(Err(())) => ("500 Internal Server Error", "device down".to_string()),
                None => {
                    lan.unknown.push(format!("{target} {params}"));
                    ("404 Not Found", "not found".to_string())
                }
            }
        };
        let response = format!(
            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{answer}",
            answer.len()
        );
        if stream.write_all(response.as_bytes()).is_err() {
            return;
        }
    }
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                out.push(u8::from_str_radix(&text[i + 1..i + 3], 16).unwrap());
                i += 2;
            }
            b'+' => out.push(b' '),
            byte => out.push(byte),
        }
        i += 1;
    }
    String::from_utf8(out).unwrap()
}

fn gen1(device: &mut Value, path: &str, query: &str) -> Option<Value> {
    let query: Vec<(String, String)> = query
        .split('&')
        .filter_map(|pair| pair.split_once('='))
        .map(|(key, value)| (decode(key), decode(value)))
        .collect();

    match path {
        "shelly" => {
            return Some(json!({
                "type": "SHSW-1", "mac": "AABBCCDDEEFF", "auth": false, "fw": "1.0.0",
                "num_outputs": device["relays"].as_array()?.len(),
            }));
        }
        "status" => {
            let relays: Vec<Value> = device["relays"]
                .as_array()?
                .iter()
                .map(|on| json!({ "ison": on }))
                .collect();
            return Some(json!({
                "relays": relays,
                "update": device["update"],
                "meters": device["meters"],
            }));
        }
        "reboot" => {
            device["reboots"] = json!(device["reboots"].as_u64().unwrap_or(0) + 1);
            return Some(json!({ "ok": true }));
        }
        "ota" => {
            device["updates"].as_array_mut()?.push(json!(query));
            return Some(json!({ "status": "updating" }));
        }
        _ => {}
    }

    if path == "settings" {
        for (key, value) in query {
            if let Some(slot) = device["settings"].get_mut(&key) {
                *slot = match value.as_str() {
                    "true" => json!(true),
                    "false" => json!(false),
                    _ => json!(value),
                };
            }
        }
        return Some(device["settings"].clone());
    }

    let id: usize = path.strip_prefix("relay/")?.parse().ok()?;
    let relay = device["relays"].get_mut(id)?;
    if let Some((_, turn)) = query.iter().find(|(key, _)| key == "turn") {
        *relay = match turn.as_str() {
            "on" => json!(true),
            "off" => json!(false),
            "toggle" => json!(!relay.as_bool()?),
            _ => return None,
        };
    }
    Some(json!({ "ison": relay.clone() }))
}

fn error(code: i64, message: &str) -> Value {
    json!({ "error": { "code": code, "message": message } })
}

fn merge(into: &mut Value, patch: &Value) {
    match (into.as_object_mut(), patch.as_object()) {
        (Some(into), Some(patch)) => {
            for (key, value) in patch {
                if let Some(slot) = into.get_mut(key) {
                    merge(slot, value);
                }
            }
        }
        _ => *into = patch.clone(),
    }
}

fn gen2(device: &mut Value, path: &str, params: &Value) -> Option<Value> {
    if path == "shelly" {
        return Some(json!({
            "id": device["id"], "mac": "AABBCCDDEEFF", "model": "SNSW-001P16EU",
            "gen": 2, "ver": device["ver"], "auth_en": false,
            "name": device["config"]["sys"]["device"]["name"],
        }));
    }
    let method = path.strip_prefix("rpc/")?;
    let (namespace, verb) = method.split_once('.')?;

    match method {
        "Shelly.GetStatus" => return Some(device["status"].clone()),
        "Shelly.GetConfig" => return Some(device["config"].clone()),
        "Shelly.GetDeviceInfo" => return Some(json!({ "ver": device["ver"] })),
        "Shelly.CheckForUpdate" => return Some(device["available"].clone()),
        "Shelly.Reboot" => {
            device["reboots"] = json!(device["reboots"].as_u64().unwrap_or(0) + 1);
            return Some(Value::Null);
        }
        "Schedule.List" => return Some(json!({ "jobs": device["jobs"] })),
        "Webhook.List" => return Some(json!({ "hooks": device["hooks"] })),
        "Shelly.Update" => {
            let stage = params["stage"].clone();
            device["updates"].as_array_mut()?.push(stage);
            return Some(Value::Null);
        }
        "Sys.SetConfig" => {
            if let Some(writes) = device["sys_writes"].as_array_mut() {
                writes.push(params["config"].clone());
            }
            merge(&mut device["config"]["sys"], &params["config"]);
            return Some(json!({ "restart_required": false }));
        }
        _ => {}
    }

    let namespace = namespace.to_ascii_lowercase();
    if !["switch", "input", "rgbw", "light"].contains(&namespace.as_str()) {
        return None;
    }
    let Some(id) = params["id"].as_u64() else {
        return Some(error(-103, "Missing required argument 'id'!"));
    };
    let key = format!("{namespace}:{id}");

    if verb == "SetConfig" {
        let Some(config) = device["config"].get_mut(&key) else {
            return Some(error(-105, "Argument 'id' not found"));
        };
        merge(config, &params["config"]);
        return Some(json!({ "restart_required": false }));
    }

    let unreadable = device["status_unreadable"] == true;
    let Some(status) = device["status"].get_mut(&key) else {
        return Some(error(-105, "Argument 'id' not found"));
    };
    let was_on = status["output"].as_bool();
    match verb {
        "GetStatus" if unreadable => {
            return Some(error(-114, "Method GetStatus failed"));
        }
        "GetStatus" => return Some(status.clone()),
        "Toggle" => status["output"] = json!(!was_on?),
        "Set" => {
            if namespace == "switch" {
                status["output"] = json!(params["on"].as_bool()?);
            } else if params.get("on").is_none() && params.get("brightness").is_none() {
                return Some(error(-103, "At least one of on or brightness is required"));
            } else {
                for (param, field) in [
                    ("on", "output"),
                    ("brightness", "brightness"),
                    ("rgb", "rgb"),
                    ("white", "white"),
                ] {
                    if let Some(value) = params.get(param) {
                        status[field] = value.clone();
                    }
                }
            }
        }
        _ => return None,
    }
    if namespace == "switch" {
        Some(json!({ "was_on": was_on? }))
    } else {
        Some(Value::Null)
    }
}
