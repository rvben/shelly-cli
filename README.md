# shelly

A fast CLI for discovering, monitoring, and controlling Shelly smart home devices.

![CI](https://github.com/rvben/shelly-cli/actions/workflows/ci.yml/badge.svg) [![crates.io](https://img.shields.io/crates/v/shelly-cli.svg)](https://crates.io/crates/shelly-cli) [![PyPI](https://img.shields.io/pypi/v/shelly-cli.svg)](https://pypi.org/project/shelly-cli/) [![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

## Features

- Auto-discovery of Shelly devices on the local network (with subnet auto-detection)
- Unified Gen1 + Gen2/Gen3 support (transparent protocol handling)
- RGB / RGBW / CCT / dimmable light control (`shelly light`, Gen2/Gen3)
- Multi-channel device support, per-plug control via `--id` (e.g., Shelly 2.5 dual relays, PowerStrip)
- Interactive watch dashboard with live power, temperature, WiFi monitoring -- and switch control
- Energy consumption tracking (total kWh per device)
- Detailed device info view (model, firmware, uptime, WiFi, temperature)
- Device health checks (temperature, WiFi signal, firmware, uptime)
- Device authentication (`--password` flag or config file)
- Device groups with filter-based and name-based definitions
- Firmware check and update across all devices
- Config backup and restore with network-safe defaults
- Schedule and webhook inspection (Gen2/Gen3)
- Device renaming and configuration from the CLI
- Structured JSON output for scripting and AI agent integration
- Shell completions with dynamic device name suggestions (bash, zsh, fish)
- Fuzzy device name matching with "did you mean?" suggestions
- Color output with automatic detection

## Install

### uv (recommended)

```bash
uv tool install shelly-cli

# Or run without installing
uvx shelly-cli --help
```

### Homebrew (macOS/Linux)

```bash
brew install rvben/tap/shelly-cli
```

### pip

```bash
pip install shelly-cli
```

### Cargo

```bash
cargo install shelly-cli
```

### Pre-built binaries

Download from [GitHub Releases](https://github.com/rvben/shelly-cli/releases).

## Quick Start

```bash
# 1. Discover devices (auto-detects your subnet)
shelly discover

# 2. See what you found
shelly devices

# 3. Check device health
shelly health
```

## Usage

### Device control

```bash
shelly on "Kitchen Light"          # Turn on
shelly off "Kitchen Light"         # Turn off
shelly toggle -n "Living Room"     # Toggle
shelly status -n "Kitchen Light"   # Get status
```

A name is matched, ignoring case, against full device names and ids first, and otherwise against a part of a device name. A name that fits more than one device is refused and the candidates are listed, so nothing is switched. The same applies to the members of a group.

For multi-channel devices (dual relays, power strips), select a specific plug/channel with `--id` (defaults to `0`). The available switch IDs are listed by `shelly info`.

```bash
shelly info -n "Office Strip"           # Lists Switch 0, Switch 1, ...
shelly on  -n "Office Strip" --id 1     # Turn on plug 1
shelly off -n "Office Strip" --id 3     # Turn off plug 3
shelly switch status -n "Office Strip" --id 2   # Status of plug 2
```

### Light control (Gen2/Gen3 RGB / RGBW / CCT / dimmable)

```bash
shelly light on  -n "Desk Lamp" --color '#00ff88'        # RGB color (hex)
shelly light on  -n "Desk Lamp" --color warm             # named color
shelly light on  -n "Desk Lamp" --rgb 0,255,136 --brightness 80
shelly light set -n "Desk Lamp" --brightness 40          # change brightness, keep power state
shelly light on  -n "Strip" --rgb 255,0,0 --white 0      # RGBW: color + white channel
shelly light on  -n "Bulb" --temp 3000 --brightness 60   # CCT: color temperature (Kelvin)
shelly light off -n "Desk Lamp"
shelly light toggle -n "Desk Lamp"
shelly light status -n "Desk Lamp"
```

`--id` selects the component on multi-light devices (default `0`). Brightness is 1-100 for RGB/RGBW and 0-100 for CCT/dimmable. `--color` accepts hex (`#rrggbb`) or a name (red, green, blue, white, warm, cyan, magenta, yellow, orange, purple, pink, off); `--rgb` takes `r,g,b` each 0-255.

### Monitoring

```bash
shelly watch                       # Interactive dashboard
shelly health                      # Health check all devices
shelly health -n "Kitchen Light"   # ...or one (--host, --name or --group)
shelly watch -g lights             # Dashboard of one group
shelly power -a                    # Power usage for all devices
shelly power -g lights --id 1      # ...only meter 1 of each device in a group
shelly energy -a                   # Total energy (kWh) per device
shelly info -n "Kitchen Light"     # Detailed device info
```

### Device management

```bash
shelly rename -n "old-name" "New Name"    # Rename device
shelly firmware check -a                   # Check for updates
shelly firmware update -a                  # Update all firmware
shelly reboot -n "Kitchen Light"          # Reboot device
```

### Configuration

```bash
shelly config get -n "Kitchen"                  # Get device config (JSON)
shelly config get -a                            # Get config for all devices
shelly config set -n "Kitchen" eco_mode true    # Set a config value
shelly config set -n "Kitchen" name "New Name"  # Rename via config
```

Supported config keys: `name`, `eco_mode`, `led_status_disable`.

### Backup and restore

```bash
shelly backup -n "Kitchen"         # Backup single device
shelly backup -a                   # Backup all devices to shelly-backups/
shelly backup -a -o ~/backups      # Custom output directory

shelly restore -n "Kitchen" shelly-backups/kitchen-2025-01-15.json
```

Restore skips network/WiFi/MQTT/cloud settings to avoid bricking devices, and fields the device only reports (MAC address, firmware id, config revision). It never writes `enhanced_security`.

On Gen2/Gen3, restore writes the system, switch and input settings; on Gen1, the top-level settings. Anything else in the backup (lights, covers, scripts, per-output Gen1 settings) is listed under `not_restored` with status `partial`. If a write fails, the command exits 4 (`partial_failure`) and names what was and was not restored.

### Schedules and webhooks

```bash
shelly schedule list -n "Kitchen"  # View device schedules (Gen2/Gen3)
shelly schedule list -a            # View all device schedules

shelly webhook list -n "Kitchen"   # View device webhooks
shelly webhook list -a             # View all device webhooks
```

### Groups

```bash
shelly group add lights "Kitchen" "Living Room" "Bedroom"
shelly group list
shelly group show lights
shelly -g lights off               # Turn off all lights
shelly -g lights status            # Status of all lights
shelly -g gen3 firmware check      # Check firmware for Gen3 devices
```

A command takes one target: `--host`, `--name`, `--group` or the device name
after `on`, `off` and `toggle`. It is refused rather than partly ignored when two
are given, when `--all` is combined with `--host` or `--name`, when the command
addresses no device, or when `info`, `config set`, `restore` or `rename` is given
a group that does not have exactly one device.

`switch`, `light`, `on`, `off`, `toggle`, `reboot` and `firmware update` try
every device they cover, and answer with one result per device; a failed one
carries `error` and `ip`. If any device failed, a change exits non-zero with
`ok` set to `false`: 4 (`partial_failure`) when others succeeded, otherwise the
code of the first failure. Reading with `switch status` or `light status` exits 0
and reports the failures in the results.

### Authentication

For devices with authentication enabled:

```bash
# Per-command
shelly --password "secret" status -a

# Or set in config file (~/.config/shelly-cli/config.toml)
# [auth]
# password = "secret"
```

`shelly watch` distinguishes rejected credentials from devices that are truly
offline. When a device shows `AUTH`, press `p` to enter a replacement password
with hidden input. The dashboard restores the normal terminal for the prompt,
saves the credential in an owner-only config file, and resumes automatically.

### Subnet

`shelly discover` scans the subnet of this machine's network interface. Pass
`--subnet` to scan another one. If no subnet can be detected, `[network] subnet`
in the config file is used:

```toml
[network]
subnet = "192.0.2.0/24"
```

### Shell completions

```bash
# Generate completions (includes dynamic device name suggestions)
shelly completions zsh > ~/.zfunc/_shelly    # zsh
shelly completions bash > /etc/bash_completion.d/shelly  # bash
shelly completions fish > ~/.config/fish/completions/shelly.fish  # fish

# After installing, tab-complete device names:
# shelly -n <TAB>  →  "Kitchen Light"  "Living Room"  "Bedroom Fan"
# shelly -g <TAB>  →  "lights"  "gen1"  "gen3"
```

## Agent Integration

Designed for scripting and AI agent use with structured, machine-readable output.

```bash
# Structured JSON output (auto-enabled when piped)
shelly status -a | jq '.data'

# Success is {"ok": true, "data": ...} on stdout. An error is one JSON line,
# the last on stderr, with a non-zero exit code
shelly -n "nonexistent" status
# {"error":{"kind":"device_not_found","message":"..."}}

# Machine-readable schema with types, targeting docs, and error kinds
shelly schema
```

The error kinds and their exit codes are listed under `errors` in `shelly schema`.

## Groups Configuration

Groups are defined in a TOML file:

```toml
# ~/.config/shelly-cli/groups.toml (Linux)
# ~/Library/Application Support/shelly-cli/groups.toml (macOS)

[groups]
lights = ["Kitchen Light", "Living Room Light", "Bedroom Light"]
gen1 = { filter = "gen1" }
gen3 = { filter = "gen3" }
all = { filter = "all" }
```

Or manage via CLI: `shelly group add`, `shelly group remove`, `shelly group show`.

## Supported Devices

| Generation | Examples | Status |
|---|---|---|
| Gen1 | Shelly 1, 1PM, 2.5, Plug S, Dimmer | Supported (switch, power, firmware, config) |
| Gen2 | Shelly Plus 1, Plus 1PM, Plus 2PM | Supported (switch, power, firmware, config, schedules, webhooks) |
| Gen3 | Shelly Mini 1PM G3, Plus series G3, PowerStrip 4 (S4PL) | Supported (switch, power, firmware, config, schedules, webhooks) |

## License

MIT License -- see [LICENSE](LICENSE) file.

## Releasing

Vership owns versioning, changelog generation, release commits, and tags. See
[the release runbook](docs/releases.md) for the verified workflow and recovery policy.
