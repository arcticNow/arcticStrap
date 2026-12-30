# arcticStrap Documentation

This directory contains the durable engineering record for arcticStrap.

## Start here

1. [`../AGENTS.md`](../AGENTS.md) — mandatory instructions for coding agents.
2. [`ROADMAP.md`](ROADMAP.md) — the ten-stage, twenty-checkpoint development plan.
3. [`ARCHITECTURE.md`](ARCHITECTURE.md) — current architecture and dependency direction.
4. [`DEVELOPMENT_LOG.md`](DEVELOPMENT_LOG.md) — chronological record of verified work.
5. [`DECISIONS.md`](DECISIONS.md) — important technical decisions and their rationale.
6. [`TESTING.md`](TESTING.md) — test strategy and actual validation evidence.

## Directory layout

```text
documentation/
├── README.md
├── ROADMAP.md
├── ARCHITECTURE.md
├── DEVELOPMENT_LOG.md
├── DECISIONS.md
├── TESTING.md
├── MILESTONE_TEMPLATE.md
├── REPORT_TEMPLATE.md
├── milestones/
│   ├── README.md
│   ├── 01-foundation.md
│   ├── 02-core-architecture.md
│   ├── 03-networking.md
│   ├── 04-plugin-api.md
│   ├── 05-roblox-integration.md
│   ├── 06-customization-configuration.md
│   ├── 07-ui-ux-accessibility.md
│   ├── 08-localization.md
│   ├── 09-updates-security-privacy.md
│   └── 10-integration-release.md
├── findings/
│   └── README.md
└── reports/
    └── README.md
```

## Documentation rules

- Record verified facts, not assumptions.
- Include dates and milestone identifiers in reports.
- Separate proposed designs from implemented behavior.
- Record commands and test outcomes exactly.
- Keep detailed investigation notes in `findings/`.
- Keep milestone-specific scope and acceptance criteria in `milestones/`.
- Keep concise completion reports in `reports/`.
- Update the architecture and decision records when meaningful design changes occur.

The repository is the source of truth. Chat summaries should point to these files rather than duplicate them.
