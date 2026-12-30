# Architecture Record

**Status:** Initial planning document. No implementation is implied by this file.

## Current direction

- Language: Rust.
- Desktop UI: Iced.
- Development host: Arch Linux.
- Intended initial target: Windows 10/11, pending real-platform verification.
- Product: arcticStrap.

## Architectural departments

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

These are responsibility areas. They do not automatically require one crate each.

## Proposed dependency direction

```text
Application shell
    |
    +-- UI (Iced)
    |     |
    |     +-- calls application services through interfaces
    |
    +-- Core runtime
    |     |
    |     +-- configuration contracts
    |     +-- localization interface
    |     +-- diagnostics interface
    |
    +-- Networking services
    +-- Roblox integration services
    +-- Customization services
    +-- Update services
    +-- Plugin/API boundary
```

The exact crate graph must be designed after repository inspection and recorded here before major implementation.

## Boundary rules

- UI code should not own networking implementation details.
- Networking should be centralized and reused by services that need it.
- Plugins must interact through explicit, versioned interfaces.
- Core functionality must not depend on arbitrary third-party plugin code.
- Configuration formats must be versioned and validated.
- Localization resources must not be scattered as hardcoded UI strings.
- Telemetry must be opt-in and separated from essential diagnostics.
- Update installation must verify authenticity and integrity.
- Roblox integration must use supported workflows and must not bypass platform security.

## Architecture changes

Record significant changes in `DECISIONS.md`, then update this file to reflect the accepted architecture. Clearly distinguish implemented components from planned components.
