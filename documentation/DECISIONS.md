# Architecture Decision Records

Record decisions that materially affect architecture, dependencies, security, compatibility, or public APIs.

Use this format:

## ADR-NNN — Decision title

- **Status:** PROPOSED / ACCEPTED / SUPERSEDED / REJECTED
- **Date:** YYYY-MM-DD
- **Milestone:** X.Y
- **Context:** What problem or requirement led to this decision?
- **Decision:** What was chosen?
- **Alternatives:** What other options were considered?
- **Consequences:** Benefits, trade-offs, risks, and migration impact.
- **Evidence:** Relevant tests, benchmarks, documentation, or findings.

---

## Initial decisions

### ADR-001 — Rust as the primary implementation language

- **Status:** ACCEPTED
- **Date:** 2026-12-30
- **Milestone:** Planning
- **Context:** The project owner selected Rust-first development.
- **Decision:** Implement the application primarily in Rust.
- **Alternatives:** None recorded.
- **Consequences:** Rust tooling, Cargo conventions, and Rust-compatible dependencies are the default. Any additional language or runtime requires justification and owner approval.

### ADR-002 — Iced as the desktop UI direction

- **Status:** ACCEPTED
- **Date:** 2026-12-30
- **Milestone:** Planning
- **Context:** The project owner selected Iced as the UI direction.
- **Decision:** Use Iced for the desktop interface, subject to compatibility and architecture validation.
- **Alternatives:** None recorded.
- **Consequences:** UI architecture should follow Iced's model and keep business logic outside view code.

### ADR-003 — Ten stages with two checkpoints each

- **Status:** PROPOSED
- **Date:** 2026-12-30
- **Milestone:** Planning
- **Context:** The project owner requested ten major development stages, each with an `.0` and `.5` checkpoint.
- **Decision:** Organize the roadmap into twenty checkpoints across ten departments.
- **Alternatives:** Feature-only sequencing.
- **Consequences:** Each checkpoint requires explicit scope, acceptance criteria, validation evidence, and owner approval.

### ADR-004 — Documentation-first agent reporting

- **Status:** PROPOSED
- **Date:** 2026-12-30
- **Milestone:** Planning
- **Context:** The project owner wants detailed Copilot findings stored in repository files rather than repeated in long chat responses.
- **Decision:** Agents maintain milestone specifications, findings, decisions, logs, and reports under `documentation/`.
- **Alternatives:** Chat-only completion reports.
- **Consequences:** The repository becomes the durable engineering record; chat summaries should remain concise and link to the relevant files.
