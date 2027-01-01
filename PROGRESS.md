# ArcticStrap Development Checklist

This persistent checklist tracks the continuation requested on 2026-12-31. `AGENTS.md` remains the authoritative specification; this file is execution state only. A requirement is complete only when implementation and validation evidence exist.

## Baseline

- [x] Read the complete `AGENTS.md` and inventory workspace files.
- [x] Confirm current worktree and preserve existing modifications.
- [x] Verify current test baseline: `cargo test --workspace --all-targets --locked` passed (97 core tests, 1 app test).
- [x] Reconfirm security boundary: do not invent Roblox publisher identity, update signing trust, or unsupported Player APIs.

## Remaining Work

### UI integration

- [x] OAuth sign-in UI and callback lifecycle: public registered-client settings, PKCE browser flow, loopback-only bounded callback, state validation, cancellation, and secure profile persistence are implemented and locally tested.
- [ ] Validate registered OAuth consent/exchange and Windows Credential Manager on Windows 10/11; requires a registered Roblox OAuth application and Windows runtime access.
- [ ] Account switcher actions and truthful Player-session behavior; no supported Player-session switch API identified.
- [ ] Install/update/repair UI, operation progress, cancellation, and recovery status; installer launch must remain disabled until publisher authenticity is verified.
- [x] Durable diagnostics event capture and generic UI action events are connected to the bounded store; event messages omit raw status/path/error details, and the Diagnostics page shows recent codes.
- [x] Wasm plugin package installation/discovery, default-deny imports, lifecycle management, explicit diagnostics capability consent, and minimal management UI are implemented with Wasmtime fuel/resource limits.
- [ ] Review the in-process Wasmtime security boundary and validate guest execution/package behavior on Windows; only diagnostics capability is supported, not installation/account/network APIs.
- [x] Optional Discord IPC integration and minimal settings/control UI are implemented; it is default-off, sends generic activity, and reports unavailable state safely.
- [ ] Verify Discord connection, reconnect, and shutdown on Windows with Discord installed/uninstalled.
- [ ] Fast Flag profile application to Player configuration; only proceed if a supported, verified Player configuration workflow is established.
- [ ] Complete loading, empty, success, and failure states for implemented actions.

### Trust and platform security

- [ ] Establish an authoritative Roblox Authenticode publisher identity from verified official provenance; implement Windows signature-chain and signer checks and tests. Blocked until the identity/source is independently verifiable.
- [ ] Establish project-owned update signing trust and secret-key operations; implement signed metadata, compatibility/version validation, package hash verification, recoverable activation, and rollback. Blocked pending project owner trust-anchor/key-management decision.
- [ ] Validate Windows Credential Manager, OAuth callback, package installer/uninstaller, process handling, and filesystem/reparse-point behavior on Windows 10 and 11.
- [ ] Validate Roblox Player install/repair/launch behavior on Windows without bypassing authentication or platform protections.

### Plugin sandbox

- [x] Select supported Wasmtime 36 LTS and define default-deny imports; only explicit Diagnostics log capability is available.
- [x] Implement bounded plugin package validation/installation and discovery.
- [x] Enforce fuel, memory, table, instance, stack limits and lifecycle failure containment.
- [x] Add failure, shutdown, permission, fuel-exhaustion, and symlink package tests.
- [x] Connect sandbox plugin lifecycle actions to the UI.
- [ ] Review and validate the in-process sandbox on Windows; process-level isolation and additional host APIs remain future security decisions.

### Optional integrations and release

- [ ] Implement optional Discord Rich Presence only after lifecycle, privacy, and Windows IPC behavior are tested.
- [ ] Complete update UI after the signed update trust and recovery implementation exists.
- [ ] Complete independent roadmap review, dependency review, and final validation suite.

## Current Session Evidence

- [x] `git diff --check` passed at baseline.
- [x] Local test baseline passed on the pinned toolchain.
- [x] OAuth callback state, listener address/target, callback rejection, and listener cancellation regressions pass.
- [x] Persistent diagnostics summary and privacy-safe UI status classifier tests pass.
- [x] Wasmtime guest lifecycle, unsupported-import rejection, fuel exhaustion, granted diagnostics logging, package persistence/reload, and symlink package rejection tests pass.
- [ ] Final continuation validation pending.

## Current Blockers

- No verified Roblox installer publisher identity is established in the repository or available local Windows artifact.
- No project-owned update signing public key, signing-key custody process, or signed metadata source is established.
- No supported Roblox Player session-switch or Fast Flag application workflow is established.
- Current environment is Linux; Windows runtime and Windows-target standard library validation are unavailable here.
