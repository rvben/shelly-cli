//! Runs the `shelly` binary against devices that keep their state, and checks
//! what each command leaves stored on them and in the CLI's own files.

mod fake;

use std::path::PathBuf;
use std::process::{Command, Output};

use fake::{Devices, Fake};
use serde_json::{Value, json};
use shelly_core::{DeviceGeneration, DeviceInfo};

struct Setup {
    fake: Fake,
    home: tempfile::TempDir,
}

impl Setup {
    /// `cached` lists (IP, name) pairs as `shelly discover` would have saved them.
    fn new(devices: Vec<(&str, Value)>, cached: &[(&str, &str)]) -> Self {
        let devices: Devices = devices
            .into_iter()
            .map(|(ip, state)| (ip.to_string(), state))
            .collect();
        let cache: Vec<DeviceInfo> = cached
            .iter()
            .map(|(ip, name)| {
                let state = &devices[*ip];
                let gen1 = state["gen"] == 1;
                let outputs = if gen1 {
                    state["relays"].as_array().unwrap().len()
                } else {
                    state["status"]
                        .as_object()
                        .unwrap()
                        .keys()
                        .filter(|key| key.starts_with("switch:"))
                        .count()
                        .max(1)
                };
                DeviceInfo {
                    ip: ip.parse().unwrap(),
                    name: Some(name.to_string()),
                    id: format!("shelly-{ip}"),
                    mac: "AABBCCDDEEFF".to_string(),
                    model: "SNSW-001P16EU".to_string(),
                    generation: if gen1 {
                        DeviceGeneration::Gen1
                    } else {
                        DeviceGeneration::Gen2
                    },
                    firmware_version: "1.0.0".to_string(),
                    auth_enabled: false,
                    num_outputs: outputs as u8,
                    num_meters: outputs as u8,
                    app: None,
                    device_type: None,
                }
            })
            .collect();
        let setup = Self {
            fake: Fake::start(devices),
            home: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(setup.config_dir()).unwrap();
        std::fs::write(
            setup.config_dir().join("devices.json"),
            serde_json::to_string(&cache).unwrap(),
        )
        .unwrap();
        setup
    }

    fn config_dir(&self) -> PathBuf {
        if cfg!(target_os = "macos") {
            self.home
                .path()
                .join("Library/Application Support/shelly-cli")
        } else {
            self.home.path().join(".config/shelly-cli")
        }
    }

    fn spawn(&self, args: &[&str]) -> Output {
        self.spawn_as("json", args)
    }

    fn spawn_as(&self, format: &str, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_shelly"))
            .args(args)
            .args(["--output", format])
            .env_clear()
            .env("HOME", self.home.path())
            .env("XDG_CONFIG_HOME", self.home.path().join(".config"))
            .env("HTTP_PROXY", format!("http://{}", self.fake.addr))
            .current_dir(self.home.path())
            .output()
            .unwrap()
    }

    fn exec(&self, args: &[&str]) -> Output {
        let output = self.spawn(args);
        assert_eq!(
            self.fake.unknown_requests(),
            Vec::<String>::new(),
            "{args:?} sent a request the fake does not serve"
        );
        output
    }

    fn run(&self, args: &[&str]) -> Value {
        let output = self.exec(args);
        assert!(
            output.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let mut envelope: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(envelope["ok"], true, "{args:?}: {envelope}");
        envelope["data"].take()
    }

    /// Run a command that has to fail: what it answered on stdout (null if
    /// nothing), its exit code and its error kind.
    fn fail(&self, args: &[&str]) -> (Value, i32, String) {
        let output = self.exec(args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!output.status.success(), "{args:?} succeeded");
        let last = stderr.lines().last().unwrap_or_default();
        let error: Value =
            serde_json::from_str(last).unwrap_or_else(|_| panic!("{args:?}: {stderr}"));
        let answer = if output.stdout.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&output.stdout).unwrap()
        };
        (
            answer,
            output.status.code().unwrap(),
            error["error"]["kind"].as_str().unwrap().to_string(),
        )
    }

    /// Run a change that has to fail for some members only, and return the
    /// result of each.
    fn partly(&self, args: &[&str]) -> Vec<Value> {
        let (answer, code, kind) = self.fail(args);
        assert_eq!((code, kind.as_str()), (4, "partial_failure"), "{args:?}");
        assert_eq!(answer["ok"], false, "{args:?}: {answer}");
        answer["data"].as_array().unwrap().clone()
    }

    /// The commands among `commands` that were not turned down as invalid input
    /// before any device was asked anything.
    fn not_refused(&self, commands: &[&[&str]]) -> Vec<String> {
        commands
            .iter()
            .filter(|args| {
                let before = self.fake.requests();
                let output = self.spawn(args);
                let stderr = String::from_utf8_lossy(&output.stderr);
                let kind = stderr
                    .lines()
                    .last()
                    .and_then(|line| serde_json::from_str::<Value>(line).ok())
                    .map(|envelope| envelope["error"]["kind"].clone());
                output.status.success()
                    || kind != Some(json!("invalid_input"))
                    || self.fake.requests() != before
            })
            .map(|args| args.join(" "))
            .collect()
    }

    /// The exit code and the structured error of a command that must fail.
    fn refuse(&self, args: &[&str]) -> (i32, Value) {
        let output = self.exec(args);
        assert!(
            !output.status.success(),
            "{args:?} succeeded: {}",
            String::from_utf8_lossy(&output.stdout)
        );
        let stderr = String::from_utf8_lossy(&output.stderr);
        let last = stderr.lines().last().unwrap();
        let mut envelope: Value = serde_json::from_str(last).unwrap();
        (output.status.code().unwrap(), envelope["error"].take())
    }
}

/// A Gen2 device with two switches, the second one on.
fn two_switches(name: &str) -> Value {
    json!({
        "gen": 2, "id": "shellyplus2pm-aabbccddeeff", "ver": "1.0.0",
        "available": {}, "updates": [],
        "status": {
            "switch:0": { "id": 0, "output": false },
            "switch:1": { "id": 1, "output": true },
        },
        "config": {
            "sys": { "device": { "name": name, "eco_mode": false } },
            "switch:0": { "id": 0, "name": "Pump", "auto_off": true },
            "switch:1": { "id": 1, "name": "Heater", "auto_off": false },
        },
    })
}

fn relay(name: &str, on: bool) -> Value {
    json!({
        "gen": 1, "relays": [on],
        "settings": { "name": name, "eco_mode_enabled": false, "led_status_disable": false },
    })
}

fn rgbw(on: bool) -> Value {
    json!({
        "gen": 2, "id": "shellyplusrgbwpm-aabbccddeeff", "ver": "1.0.0",
        "status": {
            "rgbw:0": { "id": 0, "output": on, "brightness": 20, "rgb": [1, 2, 3], "white": 7 },
        },
        "config": { "sys": { "device": { "name": "Strip" } } },
    })
}

const A: &str = "192.0.2.10";
const B: &str = "192.0.2.11";
const C: &str = "192.0.2.12";

#[test]
fn light_commands_change_only_what_was_asked() {
    let setup = Setup::new(vec![(A, rgbw(false))], &[(A, "Strip")]);
    let light = || setup.fake.device(A)["status"]["rgbw:0"].clone();
    let state = |output: bool, brightness: u8, rgb: [u8; 3], white: u8| json!({ "id": 0, "output": output, "brightness": brightness, "rgb": rgb, "white": white });

    setup.run(&["light", "set", "-n", "Strip", "--brightness", "55"]);
    assert_eq!(light(), state(false, 55, [1, 2, 3], 7));

    setup.run(&["light", "on", "-n", "Strip", "--rgb", "9,8,7"]);
    assert_eq!(light(), state(true, 55, [9, 8, 7], 7));

    setup.run(&["light", "set", "-n", "Strip", "--white", "200"]);
    assert_eq!(light(), state(true, 55, [9, 8, 7], 200));

    setup.run(&["light", "off", "-n", "Strip"]);
    assert_eq!(light(), state(false, 55, [9, 8, 7], 200));

    setup.run(&["light", "toggle", "-n", "Strip"]);
    assert_eq!(light(), state(true, 55, [9, 8, 7], 200));
}

#[test]
fn group_commands_reach_every_member_and_no_one_else() {
    let setup = Setup::new(
        vec![
            (A, two_switches("Boiler")),
            (B, relay("Porch", false)),
            (C, relay("Shed", false)),
        ],
        &[(A, "Boiler"), (B, "Porch"), (C, "Shed")],
    );

    setup.run(&["group", "add", "evening", "Boiler", "Porch"]);
    setup.run(&["group", "add", "outside", "Shed"]);
    let listed = setup.run(&["group", "list"]);
    let mut names: Vec<&str> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|group| group["name"].as_str().unwrap())
        .collect();
    names.sort_unstable();
    assert_eq!(names, ["evening", "outside"]);

    setup.run(&["switch", "on", "-g", "evening"]);
    assert_eq!(setup.fake.device(A)["status"]["switch:0"]["output"], true);
    assert_eq!(setup.fake.device(B)["relays"], json!([true]));
    assert_eq!(setup.fake.device(C)["relays"], json!([false]));

    setup.run(&["switch", "toggle", "-g", "evening"]);
    assert_eq!(setup.fake.device(A)["status"]["switch:0"]["output"], false);
    assert_eq!(setup.fake.device(B)["relays"], json!([false]));

    setup.run(&["off", "--id", "1", "-n", "Boiler"]);
    assert_eq!(setup.fake.device(A)["status"]["switch:1"]["output"], false);

    setup.run(&["group", "remove", "outside", "--yes"]);
    let listed = setup.run(&["group", "list"]);
    assert_eq!(listed["total"], 1);
    assert_eq!(listed["items"][0]["name"], "evening");
}

#[test]
fn rename_is_stored_on_the_device_and_in_the_cache() {
    let setup = Setup::new(
        vec![(A, two_switches("Boiler")), (B, relay("Porch", true))],
        &[(A, "Boiler"), (B, "Porch")],
    );

    setup.run(&["rename", "Water & Heat", "-n", "Boiler", "--yes"]);
    setup.run(&["rename", "Front Door #2", "-n", "Porch", "--yes"]);
    assert_eq!(
        setup.fake.device(A)["config"]["sys"]["device"]["name"],
        "Water & Heat"
    );
    assert_eq!(setup.fake.device(B)["settings"]["name"], "Front Door #2");

    // The new names resolve without another discovery.
    setup.run(&["on", "Water & Heat"]);
    setup.run(&["off", "Front Door #2"]);
    assert_eq!(setup.fake.device(A)["status"]["switch:0"]["output"], true);
    assert_eq!(setup.fake.device(B)["relays"], json!([false]));
}

#[test]
fn config_set_changes_the_named_setting() {
    let setup = Setup::new(
        vec![(A, two_switches("Boiler")), (B, relay("Porch", false))],
        &[(A, "Boiler"), (B, "Porch")],
    );

    for name in ["Boiler", "Porch"] {
        setup.run(&["config", "set", "eco_mode", "true", "-n", name]);
    }
    setup.run(&["config", "set", "led_status_disable", "true", "-n", "Porch"]);
    setup.run(&["config", "set", "name", "Cellar", "--host", A]);

    assert_eq!(
        setup.fake.device(A)["config"]["sys"]["device"],
        json!({ "name": "Cellar", "eco_mode": true })
    );
    assert_eq!(
        setup.fake.device(B)["settings"],
        json!({ "name": "Porch", "eco_mode_enabled": true, "led_status_disable": true })
    );
}

#[test]
fn restore_puts_each_switch_config_back() {
    let setup = Setup::new(vec![(A, two_switches("Boiler"))], &[(A, "Boiler")]);
    let saved = setup.fake.device(A)["config"].clone();

    let backup = setup.run(&["backup", "-n", "Boiler", "--dir", "out"]);
    setup.fake.edit(A, |device| {
        for id in 0..2 {
            let switch = &mut device["config"][format!("switch:{id}")];
            switch["name"] = json!("changed");
            switch["auto_off"] = json!(!switch["auto_off"].as_bool().unwrap());
        }
    });
    let file = backup["file"].as_str().unwrap();
    setup.run(&["restore", file, "-n", "Boiler", "--yes"]);

    let config = setup.fake.device(A)["config"].clone();
    assert_eq!(config["switch:0"], saved["switch:0"]);
    assert_eq!(config["switch:1"], saved["switch:1"]);
}

#[test]
fn group_backup_keeps_every_device_apart() {
    let setup = Setup::new(
        vec![(A, two_switches("Boiler")), (B, two_switches("Attic"))],
        &[(A, "Boiler"), (B, "Attic")],
    );

    let results = setup.run(&["backup", "--all", "--dir", "out"]);

    let results = results.as_array().unwrap();
    assert_eq!(results.len(), 2);
    for (result, ip) in results.iter().zip([A, B]) {
        let path = setup.home.path().join(result["file"].as_str().unwrap());
        let file: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
        assert_eq!(file["ip"], ip);
        assert_eq!(file["config"], setup.fake.device(ip)["config"]);
    }
}

#[test]
fn firmware_update_installs_stable_only_where_one_is_offered() {
    let offering = |available: Value| {
        let mut device = two_switches("x");
        device["available"] = available;
        device
    };
    let setup = Setup::new(
        vec![
            (A, offering(json!({ "stable": { "version": "1.1.0" } }))),
            (B, offering(json!({}))),
            (C, offering(json!({ "beta": { "version": "1.2.0-beta1" } }))),
        ],
        &[(A, "Stale"), (B, "Current"), (C, "BetaOnly")],
    );

    setup.run(&["firmware", "update", "--all", "--yes"]);

    assert_eq!(setup.fake.device(A)["updates"], json!(["stable"]));
    assert_eq!(setup.fake.device(B)["updates"], json!([]));
    assert_eq!(setup.fake.device(C)["updates"], json!([]));
}

#[test]
fn an_exact_name_wins_over_a_longer_one_containing_it() {
    let setup = Setup::new(
        vec![(A, relay("Porch Strip", false)), (B, relay("Porch", false))],
        &[(A, "Porch Strip"), (B, "Porch")],
    );

    setup.run(&["on", "porch"]);
    assert_eq!(setup.fake.device(A)["relays"], json!([false]));
    assert_eq!(setup.fake.device(B)["relays"], json!([true]));

    setup.run(&["group", "add", "front", "Porch"]);
    setup.run(&["off", "-g", "front"]);
    setup.run(&["toggle", "-g", "front"]);
    assert_eq!(setup.fake.device(A)["relays"], json!([false]));
    assert_eq!(setup.fake.device(B)["relays"], json!([true]));
}

#[test]
fn a_partial_name_matching_several_devices_switches_none() {
    let setup = Setup::new(
        vec![
            (A, relay("Porch Strip", false)),
            (B, relay("Porch Lamp", false)),
            (C, relay("Shed", false)),
        ],
        &[(A, "Porch Strip"), (B, "Porch Lamp"), (C, "Shed")],
    );
    setup.run(&["group", "add", "mixed", "Shed", "Porch"]);

    for args in [
        &["on", "Porch"][..],
        &["on", "-g", "mixed"],
        &["group", "show", "mixed"],
    ] {
        let (code, error) = setup.refuse(args);
        assert_eq!(code, 1, "{args:?}: {error}");
        assert_eq!(error["kind"], "invalid_input", "{args:?}: {error}");
        let message = error["message"].as_str().unwrap();
        assert!(message.contains("Porch Strip"), "{message}");
        assert!(message.contains("Porch Lamp"), "{message}");
    }
    for ip in [A, B, C] {
        assert_eq!(setup.fake.device(ip)["relays"], json!([false]), "{ip}");
    }

    // A partial name with a single match still works.
    setup.run(&["on", "lamp"]);
    assert_eq!(setup.fake.device(B)["relays"], json!([true]));
}

#[test]
fn two_devices_with_the_same_name_are_told_apart_by_id() {
    let setup = Setup::new(
        vec![(A, relay("Lamp", false)), (B, relay("Lamp", false))],
        &[(A, "Lamp"), (B, "Lamp")],
    );

    let (code, error) = setup.refuse(&["on", "Lamp"]);
    assert_eq!(code, 1, "{error}");
    let message = error["message"].as_str().unwrap();
    assert!(message.contains(&format!("shelly-{A}")), "{message}");
    assert!(message.contains(&format!("shelly-{B}")), "{message}");

    setup.run(&["on", &format!("shelly-{B}")]);
    assert_eq!(setup.fake.device(A)["relays"], json!([false]));
    assert_eq!(setup.fake.device(B)["relays"], json!([true]));
}

#[test]
fn restore_puts_the_system_settings_back_without_read_only_fields() {
    let setup = Setup::new(vec![(A, two_switches("Boiler"))], &[(A, "Boiler")]);
    setup.fake.edit(A, |device| {
        device["sys_writes"] = json!([]);
        device["config"]["sys"]["device"]["mac"] = json!("AABBCCDDEEFF");
        device["config"]["sys"]["device"]["fw_id"] = json!("20260101-000000/1.0.0");
        device["config"]["sys"]["cfg_rev"] = json!(12);
    });
    let saved = setup.fake.device(A)["config"].clone();

    let backup = setup.run(&["backup", "-n", "Boiler", "--dir", "out"]);
    setup.fake.edit(A, |device| {
        device["config"]["sys"]["device"]["name"] = json!("changed");
        device["config"]["sys"]["device"]["eco_mode"] = json!(true);
    });
    let file = backup["file"].as_str().unwrap();
    let result = setup.run(&["restore", file, "-n", "Boiler", "--yes"]);

    assert_eq!(result["status"], "restored", "{result}");
    assert_eq!(setup.fake.device(A)["config"]["sys"], saved["sys"]);
    assert_eq!(
        setup.fake.device(A)["sys_writes"],
        json!([{ "device": { "name": "Boiler", "eco_mode": false } }])
    );
}

#[test]
fn restore_fails_when_the_device_refuses_a_component() {
    let setup = Setup::new(vec![(A, two_switches("Boiler"))], &[(A, "Boiler")]);
    let file = setup.home.path().join("backup.json");
    let config = json!({
        "switch:0": { "id": 0, "name": "Restored" },
        "switch:5": { "id": 5, "name": "Gone" },
    });
    std::fs::write(&file, json!({ "config": config }).to_string()).unwrap();

    let (code, error) = setup.refuse(&["restore", "backup.json", "-n", "Boiler", "--yes"]);

    assert_eq!(
        (code, &error["kind"]),
        (4, &json!("partial_failure")),
        "{error}"
    );
    let message = error["message"].as_str().unwrap();
    assert!(message.contains("switch:5"), "{message}");
    assert!(message.contains("restored: switch:0"), "{message}");
    assert_eq!(
        setup.fake.device(A)["config"]["switch:0"]["name"],
        "Restored"
    );
}

#[test]
fn restore_names_the_components_it_leaves_alone() {
    let setup = Setup::new(
        vec![(A, two_switches("Boiler")), (B, relay("Porch", false))],
        &[(A, "Boiler"), (B, "Porch")],
    );
    let write = |config: Value| {
        std::fs::write(
            setup.home.path().join("backup.json"),
            json!({ "config": config }).to_string(),
        )
        .unwrap();
    };

    write(json!({
        "switch:0": { "id": 0, "name": "Restored" },
        "cover:0": { "id": 0, "name": "Blind" },
        "bthome": {},
        "wifi": { "sta": {} },
    }));
    let result = setup.run(&["restore", "backup.json", "-n", "Boiler", "--yes"]);
    assert_eq!(result["status"], "partial", "{result}");
    assert_eq!(result["not_restored"], json!(["cover:0"]));

    write(json!({
        "name": "Hall",
        "relays": [{ "name": "Lamp", "auto_off": 60 }],
        "wifi_sta": { "ssid": "home" },
        "device": { "type": "SHSW-1" },
    }));
    let result = setup.run(&["restore", "backup.json", "-n", "Porch", "--yes"]);
    assert_eq!(result["status"], "partial", "{result}");
    assert_eq!(result["not_restored"], json!(["relays"]));
    assert_eq!(setup.fake.device(B)["settings"]["name"], "Hall");
}

#[test]
fn a_name_that_looks_like_another_type_is_stored_as_text() {
    let setup = Setup::new(vec![(A, two_switches("Boiler"))], &[(A, "Boiler")]);

    for name in ["101", "true", "false", "nan", "inf", "1e3"] {
        setup.run(&["config", "set", "name", name, "--host", A]);
        assert_eq!(
            setup.fake.device(A)["config"]["sys"]["device"]["name"],
            name
        );
    }
}

#[test]
fn a_switch_setting_refuses_anything_but_true_or_false() {
    let setup = Setup::new(vec![(A, two_switches("Boiler"))], &[(A, "Boiler")]);

    for value in ["nan", "inf", "1", "on"] {
        let (code, error) = setup.refuse(&["config", "set", "eco_mode", value, "-n", "Boiler"]);
        assert_eq!(code, 1, "{value}: {error}");
        assert_eq!(error["kind"], "invalid_input", "{value}: {error}");
    }
    assert_eq!(
        setup.fake.device(A)["config"]["sys"]["device"]["eco_mode"],
        false
    );
}

#[test]
fn gen1_values_with_url_characters_arrive_whole() {
    let setup = Setup::new(vec![(A, relay("Porch", false))], &[(A, "Porch")]);
    let name = || setup.fake.device(A)["settings"]["name"].clone();

    for value in [
        "Tom&Jerry #1",
        "1+1 = 2",
        "50% on?",
        "a&eco_mode_enabled=true",
    ] {
        setup.run(&["config", "set", "name", value, "--host", A]);
        assert_eq!(name(), value);

        let file = setup.home.path().join("backup.json");
        std::fs::write(file, json!({ "config": { "name": value } }).to_string()).unwrap();
        setup
            .fake
            .edit(A, |device| device["settings"]["name"] = json!("changed"));
        setup.run(&["restore", "backup.json", "-n", value, "--yes"]);
        assert_eq!(name(), value);
    }
    assert_eq!(setup.fake.device(A)["settings"]["eco_mode_enabled"], false);
}

#[test]
fn was_on_is_the_state_before_the_command() {
    let setup = Setup::new(
        vec![
            (A, relay("Porch", false)),
            (B, two_switches("Boiler")),
            (C, rgbw(true)),
        ],
        &[(A, "Porch"), (B, "Boiler"), (C, "Strip")],
    );
    let was_on = |args: &[&str]| setup.run(args)[0]["was_on"].clone();

    for (verb, before) in [
        ("on", false),
        ("on", true),
        ("off", true),
        ("off", false),
        ("toggle", false),
        ("toggle", true),
    ] {
        assert_eq!(was_on(&[verb, "Porch"]), before, "Gen1 {verb}");
        assert_eq!(was_on(&[verb, "Boiler"]), before, "Gen2 {verb}");
    }
    for (verb, before) in [("on", true), ("off", true), ("toggle", false)] {
        assert_eq!(
            was_on(&["light", verb, "-n", "Strip"]),
            before,
            "light {verb}"
        );
    }
}

#[test]
fn was_on_is_null_when_the_previous_state_cannot_be_read() {
    let mut strip = rgbw(true);
    strip["status_unreadable"] = json!(true);
    let setup = Setup::new(vec![(A, strip)], &[(A, "Strip")]);

    let result = setup.run(&["light", "off", "-n", "Strip"]);

    assert_eq!(result[0]["was_on"], Value::Null, "{result}");
    assert_eq!(setup.fake.device(A)["status"]["rgbw:0"]["output"], false);
}

#[test]
fn firmware_update_by_address_works_on_a_gen1_device() {
    let mut device = relay("Porch", false);
    device["update"] =
        json!({ "has_update": true, "old_version": "1.0.0", "new_version": "1.1.0" });
    device["updates"] = json!([]);
    let setup = Setup::new(vec![(A, device)], &[]);

    let result = setup.run(&["firmware", "update", "--host", A, "--yes"]);

    assert_eq!(result[0]["status"], "updating", "{result}");
    assert_eq!(
        setup.fake.device(A)["updates"],
        json!([[["update", "true"]]])
    );
}

/// A Gen2 and two Gen1 devices, the Gen1 ones also grouped as "outside".
fn three_devices() -> Setup {
    let setup = Setup::new(
        vec![
            (A, two_switches("Boiler")),
            (B, relay("Porch", false)),
            (C, relay("Shed", false)),
        ],
        &[(A, "Boiler"), (B, "Porch"), (C, "Shed")],
    );
    setup.run(&["group", "add", "outside", "Porch", "Shed"]);
    setup
}

#[test]
fn health_covers_only_the_given_device() {
    let setup = three_devices();
    let checked = |args: &[&str]| {
        let reports = setup.run(args);
        let mut ips: Vec<String> = reports
            .as_array()
            .unwrap()
            .iter()
            .map(|report| {
                assert_eq!(report["online"], true, "{report}");
                report["ip"].as_str().unwrap().to_string()
            })
            .collect();
        ips.sort();
        ips
    };

    assert_eq!(checked(&["health", "--host", B]), [B]);
    assert_eq!(checked(&["health", "--host", A]), [A]);
    assert_eq!(checked(&["health", "-n", "Shed"]), [C]);
    assert_eq!(checked(&["health", "-g", "outside"]), [B, C]);
    assert_eq!(checked(&["health"]), [A, B, C]);
}

#[test]
fn watch_resolves_the_given_name() {
    let setup = three_devices();
    let (code, error) = setup.refuse(&["watch", "-n", "Cellar"]);
    assert_eq!(
        (code, &error["kind"]),
        (1, &json!("device_not_found")),
        "{error}"
    );
}

#[test]
fn all_cannot_be_combined_with_a_single_target() {
    let setup = three_devices();
    let ignored = setup.not_refused(&[
        &["status", "-a", "-n", "Porch"],
        &["power", "-a", "--host", B],
        &["energy", "-a", "-n", "Porch"],
        &["firmware", "check", "-a", "--host", B],
        &["firmware", "update", "-a", "-n", "Porch", "--yes"],
        &["config", "get", "-a", "-n", "Porch"],
        &["schedule", "list", "-a", "--host", A],
        &["webhook", "list", "-a", "-n", "Boiler"],
        &["backup", "-a", "-n", "Porch", "--dir", "out"],
    ]);
    assert_eq!(ignored, Vec::<String>::new());
}

#[test]
fn two_targets_at_once_are_refused() {
    let setup = three_devices();
    let ignored = setup.not_refused(&[
        &["switch", "on", "-n", "Porch", "--host", C],
        &["switch", "on", "-n", "Porch", "-g", "outside"],
        &["reboot", "--host", B, "-g", "outside", "--yes"],
        &["on", "Porch", "-n", "Shed"],
        &["on", "Porch", "--host", C],
        &["toggle", "Porch", "-g", "outside"],
    ]);
    assert_eq!(ignored, Vec::<String>::new());
    assert_eq!(setup.fake.device(B)["relays"], json!([false]));
    assert_eq!(setup.fake.device(C)["relays"], json!([false]));
}

#[test]
fn commands_without_a_target_refuse_one() {
    let setup = three_devices();
    let ignored = setup.not_refused(&[
        &["discover", "--subnet", "192.0.2.10/32", "--host", B],
        &["devices", "-n", "Porch"],
        &["group", "list", "--host", B],
        &["group", "show", "outside", "-g", "outside"],
        &["group", "add", "other", "Shed", "--host", B],
        &["group", "remove", "outside", "--yes", "--host", B],
        &["schema", "-n", "Porch"],
        &["capabilities", "--host", B],
        &["completions", "bash", "-g", "outside"],
    ]);
    assert_eq!(ignored, Vec::<String>::new());
    assert_eq!(setup.run(&["group", "list"])["total"], 1);
}

#[test]
fn one_device_commands_refuse_a_group_of_several() {
    let setup = three_devices();
    let backup = setup.run(&["backup", "-n", "Porch", "--dir", "out"]);
    let file = backup["file"].as_str().unwrap();
    setup.fake.edit(B, |device| {
        device["settings"]["eco_mode_enabled"] = json!(true);
    });

    let ignored = setup.not_refused(&[
        &["config", "set", "eco_mode", "true", "-g", "outside"],
        &["restore", file, "-g", "outside", "--yes"],
        &["info", "-g", "outside"],
    ]);
    assert_eq!(ignored, Vec::<String>::new());
    assert_eq!(setup.fake.device(B)["settings"]["eco_mode_enabled"], true);
    assert_eq!(setup.fake.device(C)["settings"]["eco_mode_enabled"], false);

    setup.run(&["group", "add", "porch-only", "Porch"]);
    setup.run(&["config", "set", "eco_mode", "false", "-g", "porch-only"]);
    assert_eq!(setup.fake.device(B)["settings"]["eco_mode_enabled"], false);
}

#[test]
fn a_group_matching_no_device_is_invalid_input() {
    let setup = three_devices();
    setup.run(&["group", "add", "nobody", "Cellar"]);

    let (code, error) = setup.refuse(&["info", "-g", "nobody"]);
    assert_eq!(
        (code, &error["kind"]),
        (1, &json!("invalid_input")),
        "{error}"
    );
}

#[test]
fn config_set_name_is_found_under_the_new_name() {
    let setup = three_devices();
    setup.run(&["config", "set", "name", "Water Heater", "-n", "Boiler"]);
    setup.run(&["config", "set", "name", "Front Door", "-n", "Porch"]);

    setup.run(&["on", "Water Heater"]);
    setup.run(&["on", "Front Door"]);
    assert_eq!(setup.fake.device(A)["status"]["switch:0"]["output"], true);
    assert_eq!(setup.fake.device(B)["relays"], json!([true]));
}

#[test]
fn restored_name_is_the_one_found_afterwards() {
    let setup = three_devices();
    for (old, new) in [("Boiler", "Water Heater"), ("Porch", "Front Door")] {
        let backup = setup.run(&["backup", "-n", old, "--dir", "out"]);
        setup.run(&["rename", new, "-n", old, "--yes"]);
        let file = backup["file"].as_str().unwrap();
        setup.run(&["restore", file, "-n", new, "--yes"]);
        setup.run(&["on", old]);
    }
    assert_eq!(setup.fake.device(A)["status"]["switch:0"]["output"], true);
    assert_eq!(setup.fake.device(B)["relays"], json!([true]));
}

/// A two-channel device and a one-channel one, grouped, drawing distinct power.
fn metered_pair() -> Setup {
    let mut boiler = two_switches("Boiler");
    boiler["status"]["switch:0"]["apower"] = json!(5.0);
    boiler["status"]["switch:1"]["apower"] = json!(9.0);
    let mut porch = relay("Porch", false);
    porch["meters"] = json!([{ "power": 3.0, "total": 60 }]);
    let setup = Setup::new(
        vec![(A, boiler), (B, porch)],
        &[(A, "Boiler"), (B, "Porch")],
    );
    setup.run(&["group", "add", "both", "Boiler", "Porch"]);
    setup
}

/// (device, meter, watts) per reading, with `None` watts for a reported error.
fn readings(results: &Value) -> Vec<(String, u64, Option<f64>)> {
    results
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| {
            (
                entry["device"].as_str().unwrap().to_string(),
                entry["meter_id"].as_u64().unwrap(),
                entry["power"]["power_watts"].as_f64(),
            )
        })
        .collect()
}

#[test]
fn power_of_several_devices_reads_only_the_given_meter() {
    let setup = metered_pair();
    let boiler = |meter, watts| ("Boiler".to_string(), meter, watts);
    let porch = |meter, watts| ("Porch".to_string(), meter, watts);

    for target in [["-g", "both"].as_slice(), &["--all"]] {
        let results = setup.run(&[&["power"], target, &["--id", "1"]].concat());
        assert_eq!(
            readings(&results),
            [boiler(1, Some(9.0)), porch(1, None)],
            "{target:?}: {results}"
        );
        let error = results[1]["error"].as_str().unwrap();
        assert!(error.contains("meter ID 1 is out of range"), "{error}");

        let results = setup.run(&[&["power"], target, &["--id", "0"]].concat());
        assert_eq!(
            readings(&results),
            [boiler(0, Some(5.0)), porch(0, Some(3.0))],
            "{target:?}: {results}"
        );

        let results = setup.run(&[&["power"], target].concat());
        assert_eq!(
            readings(&results),
            [
                boiler(0, Some(5.0)),
                boiler(1, Some(9.0)),
                porch(0, Some(3.0))
            ],
            "{target:?}: {results}"
        );
    }

    assert_eq!(setup.run(&["power", "-n", "Boiler"])["power_watts"], 5.0);
    assert_eq!(
        setup.run(&["power", "-n", "Boiler", "--id", "1"])["power_watts"],
        9.0
    );
}

/// Make the cache record `name` as having neither outputs nor meters.
fn strip_components(setup: &Setup, name: &str) {
    let path = setup.config_dir().join("devices.json");
    let mut cache: Vec<DeviceInfo> =
        serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let info = cache
        .iter_mut()
        .find(|info| info.name.as_deref() == Some(name))
        .unwrap();
    info.num_outputs = 0;
    info.num_meters = 0;
    std::fs::write(&path, serde_json::to_string(&cache).unwrap()).unwrap();
}

#[test]
fn a_device_without_a_meter_is_reported_as_such() {
    let setup = metered_pair();
    strip_components(&setup, "Porch");

    let results = setup.run(&["power", "-g", "both"]);
    let porch = &results.as_array().unwrap()[2];
    assert_eq!(porch["device"], "Porch", "{results}");
    assert_eq!(porch["power"], Value::Null, "{results}");
    assert_eq!(porch["note"], "no meter", "{results}");

    let results = setup.run(&["power", "-g", "both", "--id", "0"]);
    let error = results[1]["error"].as_str().unwrap_or_default();
    assert!(error.contains("has 0 meters"), "{results}");
}

#[test]
fn a_component_id_on_a_device_with_none_is_an_error() {
    let setup = metered_pair();
    strip_components(&setup, "Porch");

    for args in [
        ["power", "-n", "Porch"].as_slice(),
        &["switch", "on", "-n", "Porch"],
    ] {
        let output = setup.exec(args);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(!stderr.contains("panicked"), "{args:?}: {stderr}");
        assert!(!output.status.success(), "{args:?}");
        assert!(stderr.contains("has 0 "), "{args:?}: {stderr}");
        assert!(!stderr.contains("valid IDs"), "{args:?}: {stderr}");
    }
}

#[test]
fn group_reboot_answers_with_one_document() {
    let setup = three_devices();
    let reboots = |ip| setup.fake.device(ip)["reboots"].as_u64().unwrap_or(0);

    let results = setup.run(&["reboot", "-g", "outside", "--yes"]);
    assert_eq!(
        results,
        json!([
            { "device": "Porch", "status": "rebooting" },
            { "device": "Shed", "status": "rebooting" },
        ])
    );
    assert_eq!((reboots(A), reboots(B), reboots(C)), (0, 1, 1));

    setup.fake.edit(B, |device| device["down"] = json!(true));
    let results = setup.partly(&["reboot", "-g", "outside", "--yes"]);
    assert_eq!(results[0]["device"], "Porch", "{results:?}");
    assert_eq!(results[0]["ip"], B, "{results:?}");
    assert!(results[0]["error"].is_string(), "{results:?}");
    assert_eq!(results[0].get("status"), None, "{results:?}");
    assert_eq!(
        results[1],
        json!({ "device": "Shed", "status": "rebooting" })
    );
    assert_eq!((reboots(B), reboots(C)), (1, 2));

    // One device answers with an object, and fails the command when it cannot.
    assert_eq!(
        setup.run(&["reboot", "-n", "Shed", "--yes"]),
        json!({ "device": "Shed", "status": "rebooting" })
    );
    let output = setup.exec(&["reboot", "-n", "Porch", "--yes"]);
    assert!(!output.status.success());

    setup.fake.edit(C, |device| device["down"] = json!(true));
    let (answer, code, kind) = setup.fail(&["reboot", "-g", "outside", "--yes"]);
    assert_eq!((code, kind.as_str()), (2, "network_error"), "{answer}");
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(answer["data"].as_array().unwrap().len(), 2, "{answer}");
}

#[test]
fn listing_several_devices_names_the_ones_that_did_not_answer() {
    let mut up = two_switches("Boiler");
    up["jobs"] = json!([{ "id": 1, "enable": true, "timespec": "0 0 7 * * *" }]);
    up["hooks"] = json!([{ "id": 2, "enable": true, "event": "switch.on", "name": "h" }]);
    let mut down = two_switches("Attic");
    down["down"] = json!(true);
    let setup = Setup::new(vec![(A, up), (B, down)], &[(A, "Boiler"), (B, "Attic")]);

    for command in ["schedule", "webhook"] {
        let listed = setup.run(&[command, "list", "--all"]);
        assert_eq!(listed["total"], 1, "{command}: {listed}");
        assert_eq!(
            listed["items"][0]["device"], "Boiler",
            "{command}: {listed}"
        );
        let errors = listed["errors"].as_array().unwrap_or_else(|| {
            panic!("{command} dropped the failure: {listed}");
        });
        assert_eq!(errors.len(), 1, "{command}: {listed}");
        assert_eq!(errors[0]["device"], "Attic", "{command}: {listed}");
        assert_eq!(errors[0]["ip"], B, "{command}: {listed}");
        assert!(errors[0]["error"].is_string(), "{command}: {listed}");
    }

    setup.fake.edit(B, |device| {
        device["down"] = json!(false);
        device["jobs"] = json!([]);
        device["hooks"] = json!([]);
    });
    for command in ["schedule", "webhook"] {
        let listed = setup.run(&[command, "list", "--all"]);
        assert_eq!(listed.get("errors"), None, "{command}: {listed}");
    }
}

#[test]
fn a_value_the_device_cannot_take_is_invalid_input() {
    let setup = Setup::new(
        vec![(A, relay("Porch", false)), (B, rgbw(false))],
        &[(A, "Porch"), (B, "Strip")],
    );
    for command in [
        ["switch", "on", "-n", "Porch", "--id", "5"].as_slice(),
        &["power", "-n", "Porch", "--id", "5"],
        &["light", "on", "-n", "Strip", "--id", "5"],
        &["light", "on", "-n", "Strip", "--temp", "3000"],
        &["light", "on", "-n", "Strip", "--brightness", "0"],
        &["light", "on", "-n", "Strip", "--color", "nope"],
        &["light", "set", "-n", "Strip"],
    ] {
        let (answer, code, kind) = setup.fail(command);
        assert_eq!((code, kind.as_str()), (1, "invalid_input"), "{command:?}");
        assert_eq!(answer, Value::Null, "{command:?}");
    }
}

#[test]
fn light_arguments_no_device_could_take_are_refused_before_any_request() {
    let setup = Setup::new(
        vec![(A, rgbw(false)), (B, rgbw(false))],
        &[(A, "Left"), (B, "Right")],
    );
    setup.run(&["group", "add", "lamps", "Left", "Right"]);

    assert_eq!(
        setup.not_refused(&[
            &["light", "on", "-g", "lamps", "--color", "nope"],
            &["light", "on", "-g", "lamps", "--rgb", "1,2"],
            &["light", "on", "-g", "lamps", "--brightness", "101"],
            &[
                "light", "on", "-g", "lamps", "--temp", "3000", "--white", "5"
            ],
            &[
                "light", "set", "-g", "lamps", "--temp", "3000", "--rgb", "1,2,3"
            ],
            &["light", "set", "-g", "lamps"],
        ]),
        Vec::<String>::new()
    );
}

/// (device, whether it reported an error) per member result.
fn outcomes(results: &[Value]) -> Vec<(&str, bool)> {
    results
        .iter()
        .map(|entry| {
            (
                entry["device"].as_str().unwrap(),
                entry.get("error").is_some(),
            )
        })
        .collect()
}

/// A group whose first member does not answer, followed by two that do.
fn group_with_a_dead_first_member() -> Setup {
    let setup = three_devices();
    setup.run(&["group", "add", "mix", "Porch", "Boiler", "Shed"]);
    setup.fake.edit(B, |device| device["down"] = json!(true));
    setup
}

#[test]
fn a_failed_member_does_not_keep_the_others_from_switching() {
    let setup = group_with_a_dead_first_member();
    let boiler = || setup.fake.device(A)["status"]["switch:0"]["output"].clone();
    let shed = || setup.fake.device(C)["relays"][0].clone();
    let failed_porch = [("Porch", true), ("Boiler", false), ("Shed", false)];

    for (command, expected) in [
        (["switch", "on"].as_slice(), true),
        (&["switch", "off"], false),
        (&["switch", "toggle"], true),
        (&["off"], false),
        (&["on"], true),
        (&["toggle"], false),
    ] {
        let results = setup.partly(&[command, &["-g", "mix"]].concat());
        assert_eq!(outcomes(&results), failed_porch, "{command:?}");
        assert_eq!(results[0]["ip"], B, "{command:?}");
        assert_eq!(results[1]["was_on"], !expected, "{command:?}");
        assert_eq!(boiler(), expected, "{command:?}");
        assert_eq!(shed(), expected, "{command:?}");
    }

    // Reading is not a change: the failure is in the answer only.
    let results = setup.run(&["switch", "status", "-g", "mix"]);
    assert_eq!(outcomes(results.as_array().unwrap()), failed_porch);
}

#[test]
fn a_member_without_the_switch_fails_alone() {
    let setup = three_devices();
    setup.run(&["group", "add", "mix", "Porch", "Boiler", "Shed"]);

    let results = setup.partly(&["switch", "off", "-g", "mix", "--id", "1"]);
    assert_eq!(
        outcomes(&results),
        [("Porch", true), ("Boiler", false), ("Shed", true)]
    );
    assert_eq!(setup.fake.device(A)["status"]["switch:1"]["output"], false);

    // No member has it: nothing completed, so this is not a partial failure.
    let (answer, code, kind) = setup.fail(&["switch", "on", "-g", "mix", "--id", "5"]);
    assert_eq!((code, kind.as_str()), (1, "invalid_input"), "{answer}");
    assert_eq!(answer["data"].as_array().unwrap().len(), 3, "{answer}");
    assert_eq!(
        setup
            .run(&["switch", "status", "-g", "mix", "--id", "5"])
            .as_array()
            .unwrap()
            .len(),
        3
    );

    let (answer, code, kind) = setup.fail(&["switch", "on", "-n", "Porch", "--id", "5"]);
    assert_eq!((code, kind.as_str()), (1, "invalid_input"));
    assert_eq!(answer, Value::Null);
}

#[test]
fn light_commands_reach_every_member_that_has_the_light() {
    let mut dead = rgbw(false);
    dead["down"] = json!(true);
    let setup = Setup::new(
        vec![(A, relay("Porch", false)), (B, dead), (C, rgbw(false))],
        &[(A, "Porch"), (B, "Attic"), (C, "Strip")],
    );
    setup.run(&["group", "add", "lamps", "Porch", "Attic", "Strip"]);
    let strip = || setup.fake.device(C)["status"]["rgbw:0"].clone();
    let expected = [("Porch", true), ("Attic", true), ("Strip", false)];

    for (command, field, value) in [
        (["on"].as_slice(), "output", json!(true)),
        (&["off"], "output", json!(false)),
        (&["toggle"], "output", json!(true)),
        (&["set", "--brightness", "55"], "brightness", json!(55)),
    ] {
        let results = setup.partly(&[&["light"], command, &["-g", "lamps"]].concat());
        assert_eq!(outcomes(&results), expected, "{command:?}");
        assert_eq!(strip()[field], value, "{command:?}");
    }

    let results = setup.run(&["light", "status", "-g", "lamps"]);
    assert_eq!(outcomes(results.as_array().unwrap()), expected);
}

#[test]
fn a_partial_failure_in_text_mode_names_the_member_and_exits_4() {
    let setup = group_with_a_dead_first_member();
    for command in [
        ["switch", "on", "-g", "mix"].as_slice(),
        &["reboot", "-g", "mix", "--yes"],
    ] {
        let output = setup.spawn_as("text", command);
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert_eq!(output.status.code(), Some(4), "{command:?}: {stderr}");
        assert!(stderr.contains("Porch: error: "), "{command:?}: {stderr}");
        assert!(
            stderr.contains("Error: 1 of 3 devices failed"),
            "{command:?}: {stderr}"
        );
        assert!(stdout.contains("Boiler"), "{command:?}: {stdout}");
        assert!(stdout.contains("Shed"), "{command:?}: {stdout}");
        assert!(!stdout.contains("Porch"), "{command:?}: {stdout}");
    }
    assert_eq!(setup.fake.device(C)["relays"], json!([true]));
    assert_eq!(setup.fake.device(C)["reboots"], 1);
}

#[test]
fn errors_follow_an_explicit_text_output() {
    let setup = three_devices();
    let command = ["switch", "on", "-n", "Porch", "--id", "5"];
    let output = setup.spawn_as("text", &command);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "{stderr}");
    assert!(stderr.starts_with("Error: switch ID 5"), "{stderr}");
}

#[test]
fn a_failed_firmware_update_fails_the_command() {
    let offering = || {
        let mut device = two_switches("x");
        device["available"] = json!({ "stable": { "version": "1.1.0" } });
        device
    };
    let mut dead = offering();
    dead["down"] = json!(true);
    let setup = Setup::new(
        vec![(A, dead), (B, offering())],
        &[(A, "Attic"), (B, "Boiler")],
    );

    let results = setup.partly(&["firmware", "update", "--all", "--yes"]);
    assert_eq!(outcomes(&results), [("Attic", true), ("Boiler", false)]);
    assert_eq!(setup.fake.device(B)["updates"], json!(["stable"]));

    let (answer, code, kind) = setup.fail(&["firmware", "update", "-n", "Attic", "--yes"]);
    assert_eq!((code, kind.as_str()), (2, "network_error"), "{answer}");
    assert!(answer["data"][0]["error"].is_string(), "{answer}");
}

#[test]
fn the_schema_declares_what_member_results_contain() {
    let setup = group_with_a_dead_first_member();
    let output = setup.spawn(&["schema"]);
    let schema: Value = serde_json::from_slice(&output.stdout).unwrap();
    let declared = |command: &str| -> Vec<String> {
        schema["commands"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"] == command)
            .unwrap()["output_fields"]
            .as_array()
            .unwrap()
            .iter()
            .map(|field| field["name"].as_str().unwrap().to_string())
            .collect()
    };
    let answer = |args: &[&str]| -> Vec<Value> {
        let answer: Value = serde_json::from_slice(&setup.exec(args).stdout).unwrap();
        answer["data"].as_array().unwrap().clone()
    };

    for (command, args) in [
        (
            "switch status",
            ["switch", "status", "-g", "mix"].as_slice(),
        ),
        ("switch on", &["switch", "on", "-g", "mix"]),
        ("switch off", &["switch", "off", "-g", "mix"]),
        ("switch toggle", &["switch", "toggle", "-g", "mix"]),
        ("on", &["on", "-g", "mix"]),
        ("off", &["off", "-g", "mix"]),
        ("toggle", &["toggle", "-g", "mix"]),
        ("light status", &["light", "status", "-g", "mix"]),
        ("light on", &["light", "on", "-g", "mix"]),
        ("light off", &["light", "off", "-g", "mix"]),
        ("light toggle", &["light", "toggle", "-g", "mix"]),
        (
            "light set",
            &["light", "set", "-g", "mix", "--brightness", "5"],
        ),
        ("reboot", &["reboot", "-g", "mix", "--yes"]),
        (
            "firmware update",
            &["firmware", "update", "-g", "mix", "--yes"],
        ),
    ] {
        let fields = declared(command);
        let results = answer(args);
        assert_eq!(results.len(), 3, "{command}");
        for key in results.iter().flat_map(|r| r.as_object().unwrap().keys()) {
            assert!(fields.contains(key), "{command}: {key} is not declared");
        }
    }
}
