# arcticStrap

arcticStrap is a Rust-first desktop application for supported Roblox Player installation, launch, account, configuration, and customization workflows.

## Development status

The workspace includes a minimal Iced desktop UI for Roblox Player discovery and launch, OAuth account profiles, Fast Flag profiles, appearance profiles and managed assets, diagnostics export, a permission-gated host plugin API, and optional integrations including user-configured Discord Rich Presence. Account addition requires a Roblox OAuth application registration with the exact configured loopback redirect URI. Roblox Open Cloud OAuth profiles do not switch the Player's authenticated session; Fast Flag profiles are not applied to Player configuration; installer publisher authenticity remains unresolved; and third-party plugins are not executed. Live OAuth, Discord IPC, Roblox installation, and Windows behavior require Windows integration testing.

## Requirements

- Rust 1.89.0 (the repository pins this toolchain)
- Git
- Windows 10/11 for Windows runtime verification

## Windows package preparation

The manually dispatched **Windows package preparation** workflow builds an unsigned x64 ZIP and a separate SHA-256 checksum. A `vX.Y.Z` tag also starts the workflow and must match the version in Cargo metadata. The workflow uploads a short-lived Actions artifact; it does not publish a public release.

To install a downloaded package for the current Windows user, compare its checksum in PowerShell, extract the complete ZIP, then run `Install.ps1` from the extracted folder:

```powershell
$archive = '.\arcticStrap-X.Y.Z-windows-x64.zip'
$expected = (Get-Content "$archive.sha256" -Raw).Trim().Split(' ')[0]
$actual = (Get-FileHash $archive -Algorithm SHA256).Hash
if ($actual -ine $expected) { throw 'Package checksum mismatch.' }
.\Install.ps1
```

The script verifies the executable against the package manifest, installs it into a versioned per-user directory, and creates a Start Menu shortcut. Windows execution policy may block unsigned scripts; do not weaken a policy solely to run this unsigned developer/test package. To uninstall, close arcticStrap and run `Uninstall.ps1` from the extracted package. Uninstall removes application files and the shortcut but preserves configuration and Windows Credential Manager entries; remove saved accounts in arcticStrap first if their credentials should be deleted.

The checksum detects accidental corruption only. Because neither the ZIP nor its manifest is signed, it does not prove publisher identity or protect against replacement of both files. Do not treat these artifacts as trusted public releases until a publisher verification mechanism and Windows 10/11 runtime checks are available.

Before approving a release candidate, verify the checksum, install on a clean Windows 10 and Windows 11 user profile, launch the app, upgrade from the preceding package, confirm user data remains available, uninstall, and confirm application files and the Start Menu shortcut are removed while user data remains. Record failures before publishing; the current workflow does not publish releases.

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
