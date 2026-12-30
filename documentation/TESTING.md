# Testing Strategy and Evidence

This file records the testing strategy and actual validation evidence. It must not imply that tests have already been run.

## Validation status vocabulary

- `PASS` — command or check was executed and succeeded.
- `FAIL` — command or check was executed and failed.
- `BLOCKED` — unable to run because a required environment, tool, permission, or dependency was unavailable.
- `NOT RUN` — not attempted.

## General Rust checks

Once a Cargo workspace exists, use the applicable checks:

```bash
cargo fmt --check
cargo check --workspace
cargo test --workspace
cargo clippy --workspace --all-targets --all-features
```

Only run commands supported by the repository's actual configuration. Record any feature or target selection used.

## Testing layers

1. Unit tests — isolated logic and validation.
2. Integration tests — interactions across crate and service boundaries.
3. Contract tests — API and plugin interface behavior.
4. Platform tests — actual behavior on supported operating systems.
5. End-to-end tests — important user workflows.
6. Security tests — input validation, update verification, permissions, and sensitive-data handling.
7. Regression tests — reproduce and prevent previously fixed defects.
8. Performance checks — measured startup, memory, CPU, and responsiveness.

## Platform evidence

Always identify:
- Operating system and version.
- Rust toolchain version.
- Target triple.
- Relevant dependency/tool versions.
- Whether the application was run or only compiled.
- Exact commands and outcomes.

A Linux build or cross-compilation check is not proof of successful Windows runtime behavior.

## Evidence log

No application tests have been recorded yet. Add dated results as milestones are implemented.
