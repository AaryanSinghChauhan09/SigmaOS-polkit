# SigmaOS-polkit

polkit policy inspection for SigmaOS — inspect SigmaOS polkit policy, localauthority, and rules.

- **Category:** Security
- **Engine:** security
- **Language:** Rust

## Usage

```sh
sigmaos-polkit inspect [--store PATH] <command>
```

CLI surface for querying the polkit-style authorization policy store used by SigmaOS desktop components.

## Build & Test

```sh
cargo build
cargo test
```

Tests follow AAA pattern (`tests/integration_test.rs`).

Part of the SigmaOS multi-repository component ecosystem.

## See Also

- [SigmaOS](https://github.com/AaryanSinghChauhan09/SigmaOS) — fleet connector and registry
