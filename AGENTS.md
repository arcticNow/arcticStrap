# arcticStrap — Agent Instructions

This file defines the working rules for GitHub Copilot and any other coding agent working in this repository.

## 1. Project identity

- Project name: **arcticStrap** (exact product spelling).
- Primary implementation language: Rust.
- Desktop UI direction: Iced.
- Development environment: Arch Linux.
- Initial target platform: Windows 10/11, subject to explicit project-owner confirmation and compatibility review.
- Product direction: a desktop companion for managing supported Roblox Player installation, launch, configuration, and customization workflows.
- The application must not bypass Roblox authentication, security controls, or platform protections.

Do not silently rename the project, introduce a new product identity, or replace the chosen technology direction.

## 2. Repository baseline

The repository was intentionally cleared before implementation. At the start of this project, the expected existing files are:

- `LICENSE`
- `README.md`
- `AGENTS.md`
- `documentation/`

Do not assume previous source code, crates, modules, workflows, or build scripts still exist. Inspect the current repository before making changes.

Preserve the existing `LICENSE` and `README.md`. Do not rewrite, replace, or change the license without explicit approval. Update the README only when a verified project change makes an update necessary.

## 3. Operating principles

1. Inspect before editing. Read relevant source, configuration, tests, and documentation before changing them.
2. Plan before substantial implementation. State the intended files, design, risks, and validation steps in a short plan.
3. Work in bounded milestones. Follow `documentation/ROADMAP.md`; do not silently skip or combine milestones.
4. Do not invent completion. A file being created or code compiling does not prove a feature works.
5. Prefer small, reviewable changes over broad rewrites.
6. Keep responsibilities separated. Avoid unrelated functionality being placed in one crate or module.
7. Avoid unnecessary dependencies. Explain why each new dependency is needed and assess maintenance, licensing, security, and platform support.
8. Do not introduce placeholder implementations that appear complete. Mark stubs clearly and document what remains.
9. Never claim tests passed unless they were actually run and their exit status was successful.
10. Do not conceal failures, warnings, skipped tests, limitations, or incomplete work.

## 4. Milestone workflow

Every milestone follows this sequence:

1. **Inspect** — inspect the repository and relevant documentation.
2. **Plan** — write a concise implementation plan and identify risks.
3. **Implement** — make only changes in scope for the active milestone.
4. **Validate** — run appropriate formatting, compilation, tests, and static checks available in the environment.
5. **Review** — inspect the diff for regressions, unsafe behavior, unnecessary complexity, and unrelated changes.
6. **Document** — update the relevant documentation and create a milestone report.
7. **Summarize** — provide a short user-facing summary with report paths and any blockers.

Do not begin the next milestone until the project owner accepts the current milestone.

### Milestone numbering

There are ten major stages, each with two checkpoints:

- `1.0` — main implementation checkpoint for Stage 1.
- `1.5` — refinement, integration, and verification checkpoint for Stage 1.
- Continue the same pattern through `10.0` and `10.5`.

The `.5` checkpoint is not permission to skip missing implementation. It must verify and refine the corresponding `.0` work.

## 5. Documentation is the source of truth

The repository documentation is the durable record of engineering work. The chat response is only a short summary.

Before finishing a milestone:

- Update `documentation/DEVELOPMENT_LOG.md`.
- Record significant technical decisions in `documentation/DECISIONS.md`.
- Update `documentation/ARCHITECTURE.md` when architecture changes.
- Update `documentation/TESTING.md` with actual commands and outcomes.
- Create or update the relevant file under `documentation/milestones/`.
- Put detailed investigation results in `documentation/findings/`.
- Put milestone completion reports in `documentation/reports/`.

Use the templates in `documentation/MILESTONE_TEMPLATE.md` and `documentation/REPORT_TEMPLATE.md`.

Do not paste huge raw Copilot explanations into the chat. Put detailed findings, inventories, reasoning, test output summaries, and implementation notes in the appropriate documentation files. Keep the chat summary concise and link to repository-relative paths.

### Evidence and accuracy

For every reported check, record:

- Exact command or check performed.
- Environment where it was run.
- Result: `PASS`, `FAIL`, `BLOCKED`, or `NOT RUN`.
- Relevant output or a concise excerpt.
- Any limitations.

Never label a check `PASS` if it was not executed. Distinguish Linux-host validation from Windows-target validation. Do not claim Windows compatibility based only on a Linux build.

## 6. Code quality and Rust practices

- Use idiomatic, readable, maintainable Rust.
- Prefer explicit types and clear error handling.
- Avoid panics in normal application paths.
- Do not use `unwrap()` or `expect()` in production paths unless the invariant is documented and genuinely guaranteed.
- Keep `unsafe` code minimal, justified, and documented.
- Do not suppress compiler or Clippy warnings without explaining why.
- Run `cargo fmt --check` and relevant `cargo check`, `cargo test`, and `cargo clippy` commands when a Cargo workspace exists and the environment supports them.
- Do not claim a command ran if it was not run.
- Keep public APIs documented.
- Add tests for new behavior and regression tests for fixed defects.

## 7. Security, privacy, and platform boundaries

- Use HTTPS with normal certificate validation for network requests.
- Do not disable TLS verification to make a request succeed.
- Validate downloaded content and verify trusted signatures or hashes where the release/update design provides them.
- Do not execute downloaded code or plugins without an explicit, reviewed trust and permission model.
- Treat plugin content and external responses as untrusted input.
- Do not store credentials, session cookies, authentication tokens, or secrets in logs or plain-text configuration.
- Do not collect telemetry by default. Any telemetry must be opt-in, minimal, documented, and controllable by the user.
- Do not add hidden tracking, fingerprinting, or undisclosed network calls.
- Do not bypass Roblox authentication, anti-cheat, security, or platform restrictions.
- Only implement customization workflows that are supported and lawful; do not promise that unsupported client modifications will work.
- Prefer reversible operations, backups, and clear confirmation before modifying user data.

## 8. Architecture boundaries

The roadmap defines ten departments:

1. Foundation & Infrastructure
2. Core Architecture & Runtime
3. Networking & Communications
4. Plugin & API Ecosystem
5. Roblox Integration & Process Management
6. Customization & Configuration
7. UI, UX & Accessibility
8. Localization & Internationalization
9. Updates, Security, Telemetry & Diagnostics
10. Integration, Testing & Release Engineering

These are responsibility boundaries, not a demand to create ten crates immediately. Choose crate boundaries only after documenting dependency direction and the reason for each crate.

Avoid circular dependencies. Shared types should live in a deliberately designed shared layer, not in arbitrary modules.

## 9. Testing and platform honesty

- Test behavior, not merely whether code compiles.
- Add unit tests for isolated logic and integration tests for subsystem boundaries.
- Use mocks only where they improve deterministic testing; also retain meaningful tests against real interfaces where practical.
- Record unavailable test environments as `BLOCKED` or `NOT RUN`.
- Cross-compile checks do not replace running the application on the target operating system.
- Do not claim support for an OS, architecture, or Roblox version without evidence.

## 10. Git and change management

- Do not delete or overwrite user work without explicit approval.
- Do not rewrite Git history, force-push, or change remote settings unless explicitly instructed.
- Keep changes scoped to the active milestone.
- Inspect `git status` and the diff before reporting completion.
- Do not commit unless the project owner asks for a commit.
- Do not modify `LICENSE` without explicit approval.

## 11. Required final response format

After each milestone, respond with a concise report:

- **Milestone:** identifier and name.
- **Result:** completed, partially completed, or blocked.
- **Key changes:** no more than five concise bullets.
- **Validation:** commands actually run and their results.
- **Documentation updated:** repository-relative paths.
- **Outstanding issues:** blockers, known limitations, or `None`.

Put the detailed report in `documentation/reports/`. The chat response must not reproduce the entire report.

## 12. When instructions conflict

Follow this priority:

1. Explicit, current instruction from the project owner.
2. This `AGENTS.md`.
3. The approved roadmap and milestone specification.
4. Existing architecture and conventions.
5. Agent assumptions.

If a conflict could cause data loss, security risk, a breaking architectural change, or major scope expansion, stop and ask the project owner before proceeding.
