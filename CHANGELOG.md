# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/).

## [0.3.0](https://github.com/rvben/shelly-cli/compare/v0.2.5...v0.3.0) - 2026-12-24

### Breaking Changes

- fail a firmware update when a device did not take it ([20f89fa](https://github.com/rvben/shelly-cli/commit/20f89fa18f76684cd189d9bf5c76cbc06f41aa26))
- fail a group reboot when a member did not reboot ([b306eab](https://github.com/rvben/shelly-cli/commit/b306eabdf6869949e9108e58562b94202e01fe1a))
- try every device when switch or light covers a group ([1f32be5](https://github.com/rvben/shelly-cli/commit/1f32be58cfa2a615267f99eca390de4349f49b5d))
- answer a group reboot with one JSON document ([11079cc](https://github.com/rvben/shelly-cli/commit/11079cc6e9b6eebd43202c3926b128d16f1284e9))
- refuse a target the command would not act on ([7384e8e](https://github.com/rvben/shelly-cli/commit/7384e8e699429b7694bc436b4f572f5f36ab34ce))
- report the previous state in was_on, or null when unknown ([4f3a495](https://github.com/rvben/shelly-cli/commit/4f3a4958ff93f78d8a51afaa163edc8f3ccb95be))
- restore the Gen2 system config and report what was not restored ([ab83d84](https://github.com/rvben/shelly-cli/commit/ab83d84b95b8205c335efa44c89061fd6e8c1570))

### Fixed

- **discover**: ask for a subnet instead of scanning a built-in one ([3d878e3](https://github.com/rvben/shelly-cli/commit/3d878e38c28875ff2930a937b3036dd2489fc367))
- print errors as text when --output text is given ([3f7d36e](https://github.com/rvben/shelly-cli/commit/3f7d36eab0e743fd6743dd26bea3a676f3b12758))
- refuse light values no light accepts before switching anything ([ad62516](https://github.com/rvben/shelly-cli/commit/ad6251661f82a3822cb70866ba1606bf2ce177f4))
- report a value a device cannot take as invalid input ([c90cd67](https://github.com/rvben/shelly-cli/commit/c90cd670209638aa9052a9989f6027d108d2d5fc))
- name the devices a schedule or webhook listing could not read ([1aa6560](https://github.com/rvben/shelly-cli/commit/1aa6560883c9abe28e7d1abf944eee4686eb3d32))
- honour --id when power covers several devices ([dd1c264](https://github.com/rvben/shelly-cli/commit/dd1c2648be67c57775860e22e34ec2492408b6ac))
- report a component ID on a device that has none without crashing ([00531aa](https://github.com/rvben/shelly-cli/commit/00531aa19a4ad9c54c8a2f6fa26726b7b72d16fd))
- keep the cached name current after config set and restore ([51587dc](https://github.com/rvben/shelly-cli/commit/51587dc9bfc4aad7f1109ba475df7a6f9f5cb4a0))
- report a group matching no device as invalid input ([746595a](https://github.com/rvben/shelly-cli/commit/746595a5c77cd3119c469a6119007969959b87f8))
- keep the group name apart from the --name flag ([5d7b9b7](https://github.com/rvben/shelly-cli/commit/5d7b9b7d857722e5b58d45b5d1baccd1f0ebece9))
- limit health and watch to the given device or group ([a36e2fd](https://github.com/rvben/shelly-cli/commit/a36e2fd972e858e8d7a646a4dcd58d458c298342))
- **core**: flash the requested URL in the switchkit firmware update ([9d5b83f](https://github.com/rvben/shelly-cli/commit/9d5b83f4f581a031efddb71c5a6702bbc17bd5fb))
- **cli**: probe the device generation for firmware update --host ([f2a3fe0](https://github.com/rvben/shelly-cli/commit/f2a3fe0a73ebb70144b45a94a5b01a8e655f945b))
- **core**: encode Gen1 query values ([3d40c3a](https://github.com/rvben/shelly-cli/commit/3d40c3ae54e295beeac315438efb4605d97d9909))
- **core**: keep a Gen2 device name as text in config set ([1a24f32](https://github.com/rvben/shelly-cli/commit/1a24f32ab55b563970f77fc169903f1e73eb4869))
- **cli**: prefer an exact device name and refuse ambiguous partial ones ([7d4d465](https://github.com/rvben/shelly-cli/commit/7d4d4656904a805d570861ded9be03bb939e8472))
- **deps**: relock patched anyhow at the workspace root ([c78b753](https://github.com/rvben/shelly-cli/commit/c78b753421c9d687e2687a44a213e8bf0255e00c))

## [0.2.5](https://github.com/rvben/shelly-cli/compare/v0.2.4...v0.2.5) - 2026-09-27

### Fixed

- **deps**: update rustls to 0.23.45 for RUSTSEC-2026-0285 ([ff465f6](https://github.com/rvben/shelly-cli/commit/ff465f66b09088e4fefd0d8ca6232369a2c31980))

## [0.2.4](https://github.com/rvben/shelly-cli/compare/v0.2.3...v0.2.4) - 2026-08-26

### Added

- **watch**: recover device authentication in place ([1398696](https://github.com/rvben/shelly-cli/commit/13986966cb3395d417caaa2bb9e3103b77c28f6b))

## [0.2.3](https://github.com/rvben/shelly-cli/compare/v0.2.2...v0.2.3) - 2026-08-26

### Fixed

- **ci**: install pinned Rust components ([fa271a5](https://github.com/rvben/shelly-cli/commit/fa271a5f57a16bd604f9ad431f8fe144604cb03c))

### Performance

- **packaging**: make package launcher lightweight ([b67f67c](https://github.com/rvben/shelly-cli/commit/b67f67c4ca3a965589f6b8610ab806798d0f0bf6))

## [0.2.0](https://github.com/rvben/shelly-cli/compare/v0.1.12...v0.2.0) - 2026-07-20

### Breaking Changes

- **core**: typed shelly-core::Error + host-string addressing ([2a5af3f](https://github.com/rvben/shelly-cli/commit/2a5af3ff27e06e8ffa388fc4d6a3dc3aba01f8b2))

### Added

- **core**: implement switchkit::SmartDevice for Shelly ([0dd38cc](https://github.com/rvben/shelly-cli/commit/0dd38cc13eac1737d38f2b37e00536ef27629ba3))
- **core**: typed shelly-core::Error + host-string addressing ([2a5af3f](https://github.com/rvben/shelly-cli/commit/2a5af3ff27e06e8ffa388fc4d6a3dc3aba01f8b2))

### Fixed

- **core**: firmware_version honors the unknown sentinel; Error non_exhaustive ([6805f74](https://github.com/rvben/shelly-cli/commit/6805f745238968f106c7789c87126c625ecaaab6))
- **core**: don't fabricate 'unknown' metadata or misclassify hostname Shellys ([3899482](https://github.com/rvben/shelly-cli/commit/38994822b534fef7736b8647d05e395df83076a8))

## [0.1.12](https://github.com/rvben/shelly-cli/compare/v0.1.11...v0.1.12) - 2026-06-11

### Added

- make shelly CLI fully compliant with The CLI Spec v0.2 ([478bec8](https://github.com/rvben/shelly-cli/commit/478bec8953be26bd914dce0b4c70165cd0329a7b))

## [0.1.11](https://github.com/rvben/shelly-cli/compare/v0.1.10...v0.1.11) - 2026-05-24

### Added

- **light**: mark light mutating commands in schema ([d207bc4](https://github.com/rvben/shelly-cli/commit/d207bc4122883a40c3459a2a90ff194ded98ac0a))
- **light**: add shelly light command for Gen2/Gen3 RGB control ([aa5d49b](https://github.com/rvben/shelly-cli/commit/aa5d49ba6bc70a49acac70d65b4f135efe6a4958))
