# arcticStrap — Agent Instructions

This document defines the engineering standards, project requirements, development workflow, authorization rules, and roadmap for arcticStrap.

All coding agents, including GitHub Copilot, must follow these instructions.

---

## 1. Project Identity

- **Project name:** arcticStrap
- **Company:** A!_NOW
- **Primary programming language:** Rust
- **Initial UI framework:** Iced, subject to evaluation.
- **Initial supported platforms:** Windows 10 and Windows 11.
- **Future platform:** Linux.
- **Development priority:** Reliability, maintainability, security, performance, and usability.

arcticStrap is a desktop application designed to manage and customize supported Roblox Player functionality.

Its responsibilities include:

- Roblox Player installation management.
- Launching and installation recovery.
- Multiple account management.
- Fast Flag management.
- Application customization.
- Plugin and API functionality.
- External integrations.
- Application updates.
- Diagnostics and privacy controls.

The application must not bypass Roblox authentication, anti-cheat systems, platform security, or other protections.

Do not introduce functionality that violates these boundaries.

## 2. Engineering Language Policy

Rust is the primary implementation language.

Use Rust wherever practical for:

- Application logic.
- Architecture and core services.
- Networking.
- Installation management.
- Account management.
- Configuration.
- Fast Flags.
- Plugin infrastructure.
- Update functionality.
- Diagnostics.
- APIs.
- Localization infrastructure.
- Accessibility infrastructure.

### UI exception

The UI has explicit technology freedom.

A different language, framework, or technology may be used when it provides a meaningful advantage for the interface.

Do not force Rust into UI work when another suitable technology is demonstrably better.

### Other permitted formats

The following may be used where appropriate:

- TOML
- JSON
- YAML
- Markdown
- CSS
- Other configuration and documentation formats when justified.

If a programming language outside Rust is introduced outside the UI, record the reason, alternatives, and consequences as an accepted or rejected decision in this `AGENTS.md` file.

## 3. Technology Selection and Build-versus-Reuse

Do not reinvent existing technology without a clear reason.

Prefer established, maintained, reliable libraries and platform APIs.

Evaluate existing solutions before implementing custom functionality for:

- Asynchronous execution.
- HTTP communication.
- TLS and certificate validation.
- Cryptography.
- Serialization.
- Database access.
- Logging and diagnostics.
- Secure credential storage.
- Archive extraction.
- GUI functionality.
- Localization.
- Accessibility.
- Application packaging.

Potential Rust dependencies include:

- Tokio
- Reqwest
- Rustls
- Serde
- SQLite libraries
- Tracing
- OS credential-store integrations
- Iced

These are candidates, not mandatory dependencies. Evaluate suitability before adoption.

### Custom implementation policy

Custom code is appropriate for product-specific functionality that existing libraries do not provide.

Avoid unnecessary abstractions, duplicate functionality, and excessive dependencies.

### Arctic Network Engine (ANE)

ANE is the application's networking coordination layer.

It is not a custom networking protocol or replacement for established networking libraries.

ANE may coordinate:

- Request priorities.
- Download management.
- Caching.
- Retry policies.
- Cancellation.
- Concurrent operations.
- Timeouts.
- Network diagnostics.
- Application-level connectivity behavior.

Use established networking libraries underneath it.

ANE must not claim to improve Roblox gameplay ping, matchmaking, replication, or server-side performance.

## 4. Repository Baseline

Before making changes:

1. Inspect the actual repository.
2. Understand its current structure.
3. Check existing documentation and implementations.
4. Identify unfinished or incomplete work.
5. Avoid assuming that the repository matches an earlier report.

Required repository metadata and instructions include:

- `LICENSE`
- `README.md`
- `AGENTS.md`

Do not delete, replace, or overwrite existing user work without authorization.

Preserve the existing LICENSE.

Create additional directories only when they are needed.

## 5. Milestone Authorization

The roadmap describes intended development. It does not automatically authorize implementation.

Only work on the specific stage or checkpoint explicitly authorized by the project owner.

Rules:

- Do not implement future stages without authorization.
- Do not silently begin the next checkpoint.
- Do not implement multiple checkpoints because they appear related.
- Do not create future-stage scaffolding without authorization.
- Do not interpret documentation updates as permission to implement functionality.
- Stop when the authorized work is complete.

Each checkpoint must be treated as an independent development task.

Before beginning a checkpoint:

1. Confirm its scope.
2. Read its requirements.
3. Inspect relevant existing code.
4. Identify dependencies and risks.
5. Establish what completion means.

After completing it, report the result and wait for authorization.

## 6. Bug Reporting and Findings

Document significant findings in the checkpoint's completion report and development history when applicable. When no report file is authorized or available, include the finding in the required final response.

Each finding should contain:

- Finding title.
- Date discovered.
- Affected component.
- Severity.
- Description.
- Reproduction information, when available.
- Expected behavior.
- Actual behavior.
- Proposed resolution.
- Current status.

Use clear severity classifications:

- Critical
- High
- Medium
- Low
- Informational

Do not silently ignore bugs.

If a bug is directly related to the authorized checkpoint, address it within scope when possible.

If it is unrelated, document it and continue the authorized work unless it presents a serious security, data-loss, or correctness risk.

Never claim a bug is fixed without appropriate evidence.

## 7. GitHub Actions-Only Compilation and Validation

GitHub Actions is the required environment for compilation and executable validation.

### Prohibited local operations

Do not perform local:

- `cargo build`
- `cargo check`
- `cargo test`
- `cargo clippy`
- `rustc` compilation.
- Native compilation.
- Cross-compilation.
- IDE-triggered builds.
- Other local compilation or executable test operations.

Do not use another local tool as a workaround.

### Permitted local inspection

Non-compiling inspection is permitted, including:

- `git status`
- `git diff`
- Source-code inspection.
- Repository structure inspection.
- `cargo metadata --no-deps`
- `cargo fmt --check`
- Documentation review.
- Static configuration inspection.

Do not run formatting commands that modify files unless explicitly authorized.

### GitHub Actions

Use GitHub Actions for authorized:

- Compilation.
- Automated tests.
- Linting.
- Target-specific builds.
- Integration validation where supported.
- Release builds.

A successful cross-compilation does not prove that an application works at runtime on Windows.

If GitHub Actions is unavailable, report validation as `BLOCKED`.

Never substitute local compilation.

## 8. Development Workflow

Follow this workflow for every authorized checkpoint:

1. **Inspect** — Understand the existing implementation and requirements.
2. **Plan** — Identify the smallest reasonable implementation.
3. **Implement** — Make focused changes.
4. **Validate** — Use the permitted validation environment.
5. **Review** — Inspect the changes for correctness and maintainability.
6. **Document** — Update relevant documentation.
7. **Report** — Summarize the completed work and remaining issues.
8. **Stop** — Wait for authorization before continuing.

Do not overengineer.

Prefer a few complete, reliable components over many unfinished components.

## 9. Documentation Requirements

Maintain project documentation in `AGENTS.md` as the sole authoritative specification.

Do not create parallel roadmap, architecture, decision, testing, finding, report, milestone, or stage-documentation files unless the project owner explicitly authorizes a separate persistent record.

Documentation changes must reflect actual implementation and must not describe planned functionality as complete.

### Validation reporting

Record:

- Command or workflow used.
- Environment.
- Result: `PASS`, `FAIL`, `BLOCKED`, or `NOT RUN`.
- Evidence.
- Limitations.
- Unperformed validation.

Never fabricate successful validation.

### Checkpoint documentation

Every checkpoint should preserve:

- Objective.
- Scope.
- Required tasks.
- Dependencies.
- Acceptance criteria.
- Compilation requirements.
- Automated testing requirements.
- Review requirements.
- Completion status.

## 10. Roblox Player Integration

Roblox integration must use supported and legitimate application workflows.

The application may provide:

- Installation detection.
- Installation discovery.
- Version information.
- Launch management.
- Installation verification.
- Repair and recovery.
- Supported configuration management.
- Missing or damaged file detection.

Distinguish between:

- Files managed by arcticStrap.
- Files managed by Roblox.
- User-created configuration.
- Temporary application data.

Do not silently overwrite user data.

Do not bypass Roblox security or authentication.

Preserve required Roblox functionality.

Any operation that modifies an installation must be understandable and recoverable.

## 11. Account Management

Account management is an important core feature.

Support multiple account profiles where supported by legitimate Roblox authentication workflows.

Expected functionality:

- Add an account.
- Remove an account.
- View saved accounts.
- Display Roblox avatar information when available.
- Display username and display name.
- Select an account.
- Show the currently selected account.
- Handle account-specific configuration where supported.
- Handle session changes reliably.

### Credential security

- Use the operating system's secure credential storage where possible.
- Never expose credentials in logs.
- Never print authentication tokens or cookies.
- Never store sensitive credentials in plaintext configuration files.
- Never bypass Roblox authentication.
- Do not silently switch an active running session.

If switching accounts requires restarting Roblox, clearly explain this to the user.

### UI placement

The account switcher belongs in the **top-left area of the application sidebar**.

It should eventually include:

- Avatar.
- Username or display name.
- Dropdown.
- Selected-account indicator.
- Account selection.
- Add-account functionality.

Account-management backend functionality must be developed before its final UI implementation.

## 12. Fast Flag Management

Provide a manageable and understandable Fast Flag system.

Expected functionality:

- View supported flags.
- Search and filter flags.
- Edit configuration values.
- Validate entries.
- Import and export configurations.
- Manage configuration profiles.
- Reset configurations.
- Detect invalid entries.
- Detect incompatible configurations where possible.

Do not promise that undocumented or unsupported flags will work.

Clearly distinguish between verified behavior and unverified configuration.

Protect users from accidentally corrupting configuration.

Provide backup and recovery mechanisms where appropriate.

## 13. Customization and Integrations

Customization should provide meaningful functionality without unnecessary complexity.

Potential functionality includes:

- Theme management.
- Appearance profiles.
- Supported asset management.
- Import and export.
- Backup and restore.
- Portable mode.
- Global shortcuts.
- System tray integration.
- Notifications.
- Offline functionality.
- Diagnostics export.
- Crash recovery.
- Search.
- First-launch setup.

### Plugin ecosystem

Provide an extensible plugin system with a documented API.

The plugin system should eventually support:

- Plugin registration.
- Version compatibility.
- Permissions.
- Lifecycle management.
- Failure isolation.
- Trust and security checks.

Do not give plugins unrestricted access by default.

### External integrations

Potential integrations include:

- Discord Rich Presence.
- Optional community functionality.
- Supported external APIs.

Integrations must be optional where practical and must fail gracefully.

Do not introduce integrations simply to increase the feature count.

## 14. UI and Visual Direction

The UI is a major part of the final product, but its implementation must happen after the underlying functionality and security work.

### Design principles

The interface should be:

- Clean.
- Modern.
- Minimal.
- Consistent.
- Practical.
- Responsive.
- Easy to understand.
- Visually polished without being excessive.

Use restrained visual effects where supported:

- Transparency.
- Blur.
- Glass-like surfaces.
- Subtle borders.
- Depth.
- Smooth animations.
- Consistent typography.
- Good spacing.
- Appropriate icons.
- Dark theme.

Provide reasonable fallbacks when effects are unavailable.

### Layout direction

Use a practical desktop application layout.

References for design direction and functionality include:

- Bloxstrap.
- Fishstrap.
- Froststrap.

These are references, not templates to copy.

The interface should use:

- A compact sidebar.
- Clear navigation.
- Search where useful.
- Descriptive page titles.
- Short explanations.
- Grouped settings.
- Consistent toggles, dropdowns, buttons, and inputs.
- Appropriate loading and error states.

Avoid:

- Oversized decorative banners.
- Unnecessary cards.
- Excessive animations.
- Visual effects that harm performance.
- Unnecessary dashboards.
- Cluttered settings pages.

### Account switcher

Place the account switcher at the top-left of the sidebar.

Its functionality should follow the account-management requirements in Section 11.

### UI technology

The UI technology may be changed if evaluation demonstrates a meaningful improvement.

Do not sacrifice functionality, performance, accessibility, or maintainability for visual effects.

## 15. Testing Environment and Platform Compatibility

### Initial platforms

- Windows 10.
- Windows 11.

Both platforms must use the same Windows codebase.

Do not create separate Windows 10 and Windows 11 implementations without a documented technical necessity.

Linux support is deferred to a future development effort.

### Development and validation

Windows 10 is the primary development and testing environment.

Windows 11 compatibility should also be checked, using a virtual machine where practical.

Keep these validation categories separate:

1. Source inspection.
2. GitHub Actions compilation.
3. Automated testing.
4. Windows 10 runtime validation.
5. Windows 11 compatibility validation.
6. Actual Roblox Player integration testing.

A successful GitHub Actions build does not prove runtime compatibility.

### External testing

External testers may help validate real-world functionality.

Testing by the project owner's cousin is optional and requires his agreement.

Do not assume that external testing has happened until results are actually available.

Record tester feedback and reproducible issues.

## 16. Security and Privacy

Security and privacy are fundamental requirements.

### Networking

- Use HTTPS where appropriate.
- Validate TLS certificates.
- Do not disable certificate verification to make requests work.
- Validate downloaded content.
- Handle network errors safely.
- Avoid leaking sensitive information.

### Credentials

- Use secure operating-system credential storage.
- Never expose secrets in logs.
- Never store sensitive credentials in plaintext.
- Avoid unnecessary credential access.

### Updates

- Verify update authenticity and integrity.
- Protect against corrupted or unexpected update files.
- Handle interrupted updates safely.
- Avoid silently executing untrusted content.

### Plugins

- Define plugin permissions.
- Validate plugin compatibility.
- Restrict unnecessary access.
- Handle plugin failures safely.
- Document trust boundaries.

### Privacy

- No hidden tracking.
- No fingerprinting.
- No undisclosed network communication.
- Telemetry must be opt-in.
- Explain what information is collected and why.
- Provide understandable privacy controls.
- Do not collect unnecessary personal information.

### Data safety

- Prefer reversible operations.
- Back up important configuration before destructive changes.
- Provide recovery mechanisms.
- Clearly communicate potentially destructive operations.

Stop and report any serious security, privacy, or data-loss concern.

## 17. Architecture Principles

The architecture should remain modular and understandable.

Follow these principles:

- Separate UI and backend responsibilities.
- Keep core functionality independent of presentation.
- Avoid circular dependencies.
- Avoid unnecessary crates.
- Avoid duplicate implementations.
- Keep interfaces clear.
- Isolate optional integrations.
- Make failures understandable.
- Prefer explicit error handling.
- Keep configuration manageable.
- Design components for maintainability.
- Avoid abstractions without a practical purpose.

Do not introduce complex architecture for hypothetical future requirements.

Architecture should support actual project needs.

## 18. Git and Change Management

Protect repository history and user work.

Unless explicitly authorized:

- Do not commit.
- Do not push.
- Do not rewrite Git history.
- Do not force-push.
- Do not change remotes.
- Do not delete unrelated files.
- Do not overwrite unrelated user changes.
- Do not modify the LICENSE.
- Do not perform broad cleanup unrelated to the authorized task.

Keep changes focused and reviewable.

Before reporting completion, inspect the resulting diff.

## 19. Required Final Response

After completing an authorized checkpoint, provide a clear report.

Include:

1. **Milestone:** The exact checkpoint completed.
2. **Result:** Whether the work was completed.
3. **Key changes:** No more than five important changes.
4. **Validation:** Actual commands, workflows, and results.
5. **Documentation:** Files updated.
6. **Bugs:** Findings discovered or resolved.
7. **Outstanding issues:** Anything incomplete, blocked, or requiring attention.

Do not claim completion when acceptance criteria have not been met.

Do not begin another checkpoint in the final response.

## 20. Instruction Priority

When instructions conflict, follow this priority:

1. The project owner's latest explicit instruction.
2. This `AGENTS.md`.
3. The authorized roadmap checkpoint.
4. Existing project conventions.
5. Reasonable engineering assumptions.

If a conflict involves security, privacy, data loss, licensing, or bypassing platform protections, stop and report it.

Do not silently make major product decisions.

Ask for clarification when a decision materially affects architecture, security, or project direction.

---

# 21. Development Roadmap

The roadmap is divided into major stages and smaller checkpoints.

Every checkpoint must be completed and reviewed before the next checkpoint is authorized.

The roadmap is an organizational plan, not automatic permission to implement everything.

## Stage 1 — Foundation and Infrastructure

Establish a reliable project foundation.

### 1.0 — Repository and Workspace Foundation

- Establish the Rust workspace.
- Organize the initial project structure.
- Configure dependencies.
- Establish basic project conventions.
- Review repository configuration.
- Prepare the initial CI structure.

### 1.5 — Infrastructure Review

- Review workspace organization.
- Review dependency choices.
- Verify reproducibility.
- Review formatting and lint configuration.
- Inspect CI configuration.
- Document foundational decisions.

## Stage 2 — Core Architecture and Runtime

Establish the application's internal structure.

### 2.0 — Core Architecture

- Define core application responsibilities.
- Establish module boundaries.
- Define application state.
- Establish service interfaces.
- Separate UI and backend responsibilities.

### 2.5 — Runtime Reliability

- Refine error handling.
- Review state management.
- Review concurrency requirements.
- Improve lifecycle handling.
- Verify architectural consistency.

## Stage 3 — Networking and Communications

Build reliable application-level networking.

This is a major engineering priority.

### 3.0 — Networking Foundation

- Establish the networking foundation using maintained libraries.
- Implement application-level HTTP communication.
- Establish connection and request management.
- Support downloads.
- Implement sensible timeout handling.
- Establish error reporting.
- Consider Windows networking compatibility from the beginning.

### 3.5 — Networking Reliability

Implementation status: ANE uses a bounded, cancellation-safe priority scheduler for both HTTP requests and downloads. Higher-priority waiters are admitted first with FIFO ordering among equal priorities; scheduler admission and cancellation have regression tests. Cache, retry, proxy, and download verification behavior remains subject to platform integration testing.

- Improve cancellation.
- Improve concurrent operations.
- Implement appropriate retry and backoff policies.
- Add caching where useful.
- Support proxy configuration where practical.
- Validate downloaded content.
- Improve TLS and certificate handling.
- Improve network diagnostics.
- Review performance and resource usage.

ANE must remain an application-level coordination layer.

## Stage 4 — Localization, Accessibility and Quality-of-Life Foundations

Establish supporting functionality before the larger core feature set.

### 4.0 — Localization and Accessibility Foundations

- Establish localization architecture.
- Separate user-facing strings from application logic.
- Establish accessibility considerations.
- Review keyboard navigation requirements.
- Establish consistent text and error presentation.

### 4.5 — Notifications and Quality of Life

- Establish notification infrastructure.
- Define application notification behavior.
- Support useful background status information.
- Review system tray requirements.
- Establish sensible defaults and user controls.

## Stage 5 — Roblox Installation Management

Implement supported Roblox installation functionality.

### 5.0 — Installation Detection and Launching

Implementation status: Windows detection, version discovery, Player launch, Roblox CDN HTTPS downloads, PE structure checks, locally computed package digests, and installer-backed install/update flows are implemented. These checks do not authenticate Roblox publisher provenance; installer authenticity verification remains unresolved and must be added before claiming trusted package verification. Source and runtime validation remain subject to Windows testing.

- Detect Roblox Player installations.
- Discover installation locations.
- Read available version information.
- Establish supported launching workflows.
- Distinguish managed and unmanaged files.

### 5.5 — Installation Repair and Recovery

Implementation status: Repair, package structure/digest checks, optional caller-supplied installation-manifest verification, installer-result checks, progress, cancellation, and persisted operation recovery are implemented. Package authenticity and trusted manifest provenance are unresolved. Roblox installer behavior and file verification still require Windows integration testing.

- Detect missing or damaged files where possible.
- Implement supported repair workflows.
- Verify installation state.
- Protect user data.
- Improve recovery and error reporting.

## Stage 6 — Account Management

Implement legitimate multiple-account management.

### 6.0 — Account Profiles

Implementation status: Roblox OAuth PKCE authorization, user profile lookup, profile persistence, and Windows Credential Manager token storage are implemented. The Accounts UI accepts a registered public client ID and loopback redirect, opens the system browser, validates a bounded loopback callback and state, supports cancellation, and stores tokens through the secure backend. OAuth registration, live consent/token exchange, and Credential Manager require Windows integration testing.

- Establish account profile structures.
- Implement supported account addition.
- Implement account removal.
- Display available account information.
- Integrate secure credential storage.
- Establish account selection logic.

### 6.5 — Account Reliability

Implementation status: Token refresh, account selection, recoverable profile persistence, and explicit reporting that Player session state is unchanged are implemented. Roblox OAuth does not provide a supported Player-session switching workflow in this backend.

- Improve account switching.
- Handle session changes.
- Handle expired or invalid sessions.
- Protect credentials.
- Improve account recovery and error handling.
- Verify that account operations do not expose sensitive data.

## Stage 7 — Fast Flag Management

Implement configuration management.

### 7.0 — Fast Flag Core

Implementation status: The current official Player allowlist can be fetched through ANE; supported/unverified flags, type validation, filtering, and profile editing are implemented. Profiles are not applied to Roblox Player configuration. Allowlist response parsing and Roblox Player behavior require Windows integration testing.

- Establish Fast Flag configuration structures.
- View and edit supported flags.
- Implement search and filtering.
- Validate configuration values.
- Establish configuration profiles.

### 7.5 — Fast Flag Reliability

Implementation status: Import/export, profile reset and removal, backups, invalid-entry detection, conflict-group reporting, recovery, and recoverable active-profile selection are implemented. The minimal UI lists saved values and supports loading/editing/removal and non-default profile removal. Actual Player acceptance of local values remains subject to Windows integration testing; no Player configuration application workflow is implemented.

- Implement import and export.
- Improve compatibility checks.
- Add reset functionality.
- Improve backup and recovery.
- Handle invalid configurations safely.
- Document supported and unverified behavior.

## Stage 8 — Customization and Asset Management

Implement practical customization functionality.

### 8.0 — Customization Foundation

Implementation status: Appearance profiles support dark/light/system modes, validated accent colors, profile import/export/reset, and content-addressed PNG/JPEG/WebP asset storage with size/type/integrity checks. This backend does not include a UI or automatically apply assets to Roblox.

- Establish theme and appearance configuration.
- Implement appearance profiles.
- Establish supported asset management.
- Define customization boundaries.
- Keep user configuration manageable.

### 8.5 — Customization Reliability

Implementation status: Profile writes use backups and recoverable reads; managed assets reject symlinks, unsupported types, oversized files, and integrity mismatches. Referenced assets cannot be removed. SVG is intentionally unsupported because a safe sanitizer is not present. Portable mode selects a stable executable-local data root, copies missing files on mode transitions without overwriting destination conflicts, preserves the source tree, and skips symlinks. The setting is exposed in Settings and requires restart for services to reopen against the migrated data root. Conflicting files remain in their source location and require user review. Filesystem/runtime behavior still requires Windows testing.

- Implement backup and restore.
- Improve import and export.
- Handle invalid assets.
- Improve recovery.
- Review portable-mode requirements.

## Stage 9 — Plugin and API System

Establish extensibility without compromising security.

### 9.0 — Plugin and API Foundation

Implementation status: Plugin metadata validation, API version checks, declared/granted permissions, host-owned API routes, and lifecycle controls are implemented. Persistent package installation/discovery accepts bounded `plugin.json` plus WebAssembly modules and stores explicit grants. Wasmtime runs guest `plugin_start`/`plugin_stop` exports without WASI; unknown imports fail closed, and only a bounded diagnostics log import is available when requested and granted. Windows runtime and package behavior still need validation.

- Define plugin architecture.
- Establish API boundaries.
- Implement plugin registration.
- Define plugin metadata.
- Establish version compatibility requirements.
- Define initial permission requirements.

### 9.5 — Plugin Reliability and Security

Implementation status: API calls require enabled state and explicit permission; callbacks and Wasm traps are contained, API handlers are drained before shutdown, and active package removal is rejected. The Wasmtime compartment has instruction fuel, stack, memory, table, and instance limits and exposes no file/network/process host capability; only diagnostics logging is currently supported. This is an in-process WebAssembly sandbox, not OS process isolation. Review of the pinned runtime, Windows validation, and future host API capabilities remain necessary.

- Improve plugin lifecycle handling.
- Establish compatibility checks.
- Improve trust and permission handling.
- Isolate plugin failures where practical.
- Document the plugin API.
- Review plugin security boundaries.

## Stage 10 — External Integrations

Implement optional integrations.

### 10.0 — Integration Foundation

Implementation status: Optional integration lifecycle and exact-host HTTPS API interfaces are implemented. Discord IPC Rich Presence uses the maintained discord-rich-presence crate, requires a user-provided application ID, remains disconnected by default, reports unavailable state when Discord is absent, supports explicit reconnect/disconnect, sends only generic arcticStrap activity, and clears/closes IPC on shutdown. Windows/Discord runtime behavior still requires integration testing.

- Establish integration interfaces.
- Implement supported Discord Rich Presence functionality.
- Establish external API integration patterns.
- Define optional community functionality where justified.

### 10.5 — Integration Reliability

Implementation status: Duplicate IDs are rejected, integration errors become unavailable/failed statuses, and external requests require explicit HTTPS host allowlists and ANE cancellation. Discord lifecycle and failure behavior are implemented; Windows/Discord runtime testing remains unverified.

- Improve connection handling.
- Handle unavailable external services.
- Respect user permissions and preferences.
- Improve failure isolation.
- Document integration behavior.

## Stage 11 — Update System and Recovery

Implement application update functionality.

### 11.0 — Update Foundation

Implementation status: Not implemented. A signed update metadata format and trusted publisher verification mechanism have not been selected; no update download or installation flow is exposed.

- Establish update checking.
- Implement update metadata handling.
- Support update downloads.
- Verify update integrity.
- Establish safe installation workflows.

### 11.5 — Update Reliability

Implementation status: Not implemented. Rollback and interrupted-update recovery require the trusted update installation workflow from Stage 11.0.

- Handle interrupted updates.
- Improve recovery.
- Establish rollback where practical.
- Protect against corrupted update files.
- Improve update diagnostics.
- Verify update security.

## Stage 12 — Diagnostics and Privacy

Establish transparent diagnostics and privacy functionality.

### 12.0 — Diagnostics

Implementation status: Bounded diagnostic events are persisted, UI status changes are recorded with generic non-sensitive messages, recent event codes are shown in the Diagnostics page, and explicit JSON export uses privacy preferences and basic sensitive-marker redaction. File-backed structured logs, crash reporting, and complete secret redaction are not implemented.

- Establish structured logging.
- Implement useful diagnostic information.
- Support diagnostic export.
- Improve crash reporting and recovery.
- Ensure sensitive information is excluded.

### 12.5 — Privacy Controls

Implementation status: Telemetry defaults off and the diagnostics API requires opt-in before producing a telemetry payload. Durable preference loading, a UI, telemetry transport/retention controls, and comprehensive redaction remain incomplete.

- Establish telemetry controls.
- Make telemetry opt-in.
- Document collected information.
- Provide clear privacy settings.
- Prevent hidden tracking and undisclosed communication.
- Review data retention and handling.

## Stage 13 — Security Review and Hardening

Complete the security work before final UI implementation.

### 13.0 — Security Audit

Implementation status: Source review identified and addressed several network retry, operation persistence, callback validation, path, and privacy-message issues in prior and current work. This is not a complete security audit; installer authenticity and plugin sandboxing remain unresolved.

- Review credential handling.
- Review networking security.
- Review plugin permissions.
- Review update integrity.
- Review configuration safety.
- Review application data handling.
- Identify security weaknesses.

### 13.5 — Security Refinement

Implementation status: Input validation, permission checks, host allowlists, safe failure states, and tests were added across the implemented backends. Windows security validation and a complete remediation pass remain outstanding.

- Address identified issues.
- Improve validation.
- Review error handling.
- Review sensitive data exposure.
- Verify privacy requirements.
- Document remaining limitations.
- Perform a final security-focused review.

## Stage 14 — UI Architecture and Design System

Prepare the UI after the core functionality and security work.

### 14.0 — UI Architecture

Implementation status: A presentation-independent page model, sidebar regions, account-switcher placement, accessible navigation descriptions, view states, and design tokens are defined. No UI framework dependency or window/widget implementation is present.

- Evaluate the selected UI technology.
- Establish the UI structure.
- Define navigation.
- Establish reusable controls.
- Define the sidebar layout.
- Define account-switcher placement.
- Establish application themes.

### 14.5 — UI Foundation

Implementation status: Initial compact layout tokens and accessible navigation semantics are present. Reusable rendered controls, typography/icon assets, loading/error widgets, keyboard interaction, and framework integration remain for Stage 15 implementation.

- Establish typography and spacing.
- Establish icons and visual consistency.
- Define settings-page patterns.
- Establish loading, error, and empty states.
- Review accessibility.
- Verify that UI architecture integrates cleanly with backend services.

## Stage 15 — Complete UI Implementation

Build the actual user interface.

This stage contains additional checkpoints because the UI is a substantial part of the finished application.

### 15.0 — Application Shell

Implementation status: The Iced application window, sidebar navigation, account area, page routing, visible status feedback, and essential empty/error states are implemented. The account area routes to profiles but is not a complete account switcher; the Player session is not changed.

- Implement the main application window.
- Implement the sidebar.
- Implement navigation.
- Implement the top-left account area.
- Establish page layout.
- Implement essential application states.

### 15.5 — Core Feature Interfaces

Implementation status: The UI supports installation discovery and launch, OAuth account addition using a registered client, saved account listing/selection/removal, Fast Flag catalog refresh/profile selection/create/edit/remove, appearance theme selection and asset import, and diagnostics export/privacy preference controls. UI action outcomes are recorded as generic, non-sensitive diagnostic events. Install/update/repair operations, Fast Flag application to Player configuration, and other unsupported workflows are not exposed.

- Implement installation management views.
- Implement account management views.
- Implement Fast Flag views.
- Implement customization views.
- Implement settings pages.
- Connect interfaces to existing backend functionality.

### 15.6 — Advanced Feature Interfaces

Implementation status: Plugin page supports sandboxed package discovery/installation, explicit diagnostics capability consent, enable/disable/removal controls, and status. The integration page configures and controls optional Discord IPC presence. Update page explains that updates are unavailable without trusted signed metadata. Signed update workflows and richer diagnostics controls remain incomplete.

- Implement plugin management views.
- Implement integration settings.
- Implement update interfaces.
- Implement diagnostics and privacy interfaces.
- Implement relevant configuration and profile controls.

### 15.7 — Visual Refinement

- Refine the dark theme.
- Improve spacing and typography.
- Add restrained transparency and blur where supported.
- Refine borders and depth.
- Improve icons.
- Improve visual consistency.
- Avoid unnecessary decoration.

### 15.8 — Interaction and Responsiveness

- Improve transitions and animations.
- Review window resizing.
- Improve keyboard navigation.
- Review accessibility.
- Improve interaction feedback.
- Review loading and error states.
- Verify that effects do not compromise performance.

### 15.9 — UI Integration Review

Implementation status: Core page routes are covered by tests and the application crate builds on the local Linux validation host. Backend integration is partial as described in 15.5 and 15.6; Windows interaction, accessibility, resizing, and runtime review remain outstanding.

- Review all implemented pages.
- Verify backend integration.
- Review navigation consistency.
- Check account-switcher behavior.
- Review application responsiveness.
- Identify and resolve UI defects.
- Document remaining issues.

## Stage 16 — Final Integration and Compatibility

Prepare the complete application for final review.

### 16.0 — System Integration

- Review interactions between major subsystems.
- Verify application lifecycle behavior.
- Review networking and download integration.
- Review account and installation workflows.
- Review plugin and integration boundaries.
- Identify cross-component issues.

### 16.5 — Compatibility and Reliability

Implementation status: Linux-hosted source checks and tests have passed, but Linux is not a supported runtime target. Windows-target compilation is blocked in the current environment because its standard library target is unavailable; Windows 10/11 runtime and Roblox integration testing have not been performed.

- Review Windows 10 compatibility.
- Review Windows 11 compatibility.
- Validate supported workflows.
- Review resource usage.
- Review failure recovery.
- Perform authorized automated testing.
- Document compatibility limitations.

## Stage 17 — Final Review and Testing Preparation

This is a major review checkpoint, not an excuse to introduce additional features.

### 17.0 — Complete Project Review

- Review the entire codebase.
- Review architecture and dependencies.
- Review security and privacy.
- Review networking reliability.
- Review account and installation behavior.
- Review configuration safety.
- Review UI consistency.
- Review documentation.
- Identify unfinished functionality.
- Resolve critical and high-priority defects.
- Document all remaining limitations.

### 17.5 — Testing Preparation

- Prepare testing builds through GitHub Actions.
- Establish a testing checklist.
- Prepare reproducible test scenarios.
- Review installation and update procedures.
- Prepare Windows 10 and Windows 11 testing.
- Prepare external tester instructions.
- Document testing requirements and expected results.

External testing by the project owner's cousin is optional and only proceeds with his agreement.

Do not claim external testing has been completed until it actually has.

## Stage 18 — Packaging and Release Preparation

Prepare arcticStrap for distribution.

### 18.0 — Packaging

- Establish application packaging.
- Prepare installation and uninstallation workflows.
- Review application metadata.
- Establish release automation.
- Prepare user-facing documentation.
- Verify packaged application integrity.

### 18.5 — Release Candidate Review

- Perform clean installation checks.
- Review upgrade behavior.
- Review uninstallation behavior.
- Review release documentation.
- Review final compatibility results.
- Verify release artifacts.
- Confirm that critical issues are resolved.
- Prepare the first release candidate.

---

# Roadmap Rules

Every checkpoint requires:

1. A clearly defined objective.
2. A limited and documented scope.
3. An implementation plan.
4. Completion of required tasks.
5. GitHub Actions compilation where applicable.
6. Automated tests where applicable.
7. Code review.
8. Documentation updates.
9. An honest completion report.

A checkpoint must not be marked complete simply because its code has been written.

Do not skip checkpoints.

Do not combine checkpoints without explicit authorization.

Do not implement future stages early.

The roadmap may be revised by the project owner when new information or technical requirements justify a change.

The goal is a reliable, maintainable, secure and usable application—not the largest possible feature list.

**One authorized checkpoint at a time.**
