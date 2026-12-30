# arcticStrap

arcticStrap is a Rust-first desktop application for supported Roblox Player installation, launch, account, configuration, and customization workflows.

## Development status

The workspace includes Rust backend services for supported Roblox Player discovery and installer workflows, Open Cloud OAuth account profiles, Fast Flag profiles, appearance profiles and managed assets, a permission-gated host plugin API, and optional external integration interfaces. There is no desktop UI yet. Roblox Open Cloud OAuth profiles do not switch the Player's authenticated session; Fast Flag profiles are not applied to Player configuration; installer publisher authenticity remains unresolved; third-party plugins are not executed; and Discord Rich Presence is not implemented.

## Requirements

- Rust 1.85.1 (the repository pins this toolchain)
- Git
- Windows 10/11 for Windows runtime verification

## Build and check

The repository is designed for GitHub Actions validation. Local application compilation is restricted by the project engineering instructions.

Formatting may be checked locally without compiling:

```bash
cargo fmt --all -- --check
```

CI executes workspace checks, tests, Clippy, and Windows target validation.

## Repository layout

```text
crates/arcticstrap-core/  Shared foundation and backend services
crates/arcticstrap/       Minimal application entry point
.github/workflows/       Continuous integration
```

## Project requirements

[`AGENTS.md`](AGENTS.md) is the authoritative specification and roadmap.
