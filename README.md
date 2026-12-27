<div align="center">

<img src="assets/app_icon.png" alt="Explorer New Menu Manager icon" width="96" height="96" />

# Explorer New Menu Manager

**Safely add, remove, toggle, and back up file types in Windows File Explorer's right-click → New context menu.**

A fast, lightweight native Windows 10 & Windows 11 desktop utility built in **Rust** with a **WinUI 3 / Fluent Design** UI and direct **Win32 Registry API** integration — no WebView2, no Electron, no background service.

[![Release](https://img.shields.io/github/v/release/jaixmario/explorer-new-menu-manager?style=flat-square&color=0078D4)](https://github.com/jaixmario/explorer-new-menu-manager/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/jaixmario/explorer-new-menu-manager/total?style=flat-square&color=0F7B0F)](https://github.com/jaixmario/explorer-new-menu-manager/releases)
[![Build](https://img.shields.io/github/actions/workflow/status/jaixmario/explorer-new-menu-manager/release.yml?style=flat-square&label=build)](https://github.com/jaixmario/explorer-new-menu-manager/actions)
[![Platform](https://img.shields.io/badge/Windows-10%20%7C%2011-0078D4?style=flat-square&logo=windows11&logoColor=white)](https://github.com/jaixmario/explorer-new-menu-manager/releases/latest)
[![Rust](https://img.shields.io/badge/Rust-2024%20Edition-orange?style=flat-square&logo=rust)](https://www.rust-lang.org/)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue?style=flat-square)](LICENSE)

[**Download Installer (`Setup.exe`)**](https://github.com/jaixmario/explorer-new-menu-manager/releases/latest) · [**Download Portable (`.exe`)**](https://github.com/jaixmario/explorer-new-menu-manager/releases/latest) · [**Report Bug**](https://github.com/jaixmario/explorer-new-menu-manager/issues) · [**Request Feature**](https://github.com/jaixmario/explorer-new-menu-manager/issues)

</div>

---

## Why Explorer New Menu Manager?

Customizing Windows Explorer's **Right-Click → New** (`ShellNew`) menu normally requires digging through `regedit`, worrying about breaking file associations, and restarting Explorer manually. **Explorer New Menu Manager** turns that into a safe, reversible, one-click experience:

| Highlight | What you get |
| :--- | :--- |
| **WinUI 3 Fluent UI** | Clean Windows 11-style Dark & Light themes, smooth ToggleSwitches, `Segoe UI Variable` typography, and zero browser runtime |
| **53 Ready-Made Templates** | One-click presets for Python, Rust, Go, TypeScript, React, C/C++, Java, C#, Kotlin, SQL, JSON, YAML, TOML, Markdown, Shell, PowerShell & more |
| **6 One-Click Starter Packs** | Install only missing extensions for *Web Essentials*, *Systems & Native*, *Backend & App*, *Data & Config*, *Scripts & DevOps*, or *Docs & Notes* |
| **Windows 11 Aware** | Scans `.ext\ShellNew` and ProgId-scoped `.ext\<ProgId>\ShellNew` keys and offers a one-click **Fix Win11** button for missing ProgId associations |
| **Safe & 100% Reversible** | Automatic pre-change recursive backups, one-click **Undo**, **Dry-Run Mode**, overwrite confirmation, and live post-apply registry verification |
| **Standard User First** | Runs as `asInvoker`; `HKCU` edits need no admin prompt, and UAC elevation is requested only for `HKLM` |
| **Portable or Installer** | Single ~5.2 MB portable `.exe` **or** ~7.5 MB self-contained WinUI 3 Setup Wizard with custom folder picker, shortcuts, and uninstaller |

---

## Quick Start

1. Download from [**Releases**](https://github.com/jaixmario/explorer-new-menu-manager/releases/latest):
   - **`ExplorerNewMenuManager-Setup.exe`** — Guided installer (choose install folder, Start Menu/Desktop shortcuts, Windows Installed Apps entry, and built-in uninstaller).
   - **`ExplorerNewMenuManager.exe`** — Standalone portable app (no install needed).
2. Open the **Home** tab to quick-add any extension (e.g. `.py`, `.sql`, `.rs`, `.md`) or install a **Starter Pack**.
3. If a new item doesn't appear immediately in File Explorer's right-click **New** menu, click **Refresh** or **Restart** in the sidebar.

---

## Full Feature List

- **File Extension Manager**: Add, customize, toggle on/off, inspect, and remove `ShellNew` entries.
- **Safe Disable / Enable**: Disabling moves `ShellNew` values (preserving exact Win32 types) into `ShellNew.enmm_disabled` so original data is never lost and re-enabling is instant.
- **NullFile & FileName Template Modes**:
  - `NullFile`: creates an empty file instantly.
  - `FileName`: copies a starter template or your own custom template file (`%LOCALAPPDATA%\ExplorerNewMenuManager\Templates\` for `HKCU`, `%WINDIR%\ShellNew\` for `HKLM`).
- **Backup, Undo & `.reg` Export**:
  - Automatic JSON snapshots before every registry change (preserving `REG_SZ`, `REG_EXPAND_SZ`, `REG_BINARY`, `REG_DWORD`, `REG_QWORD`, `REG_MULTI_SZ`, and `REG_NONE`).
  - Automatic rollback if any step fails during apply.
  - Export backups or entries as UTF-16LE (BOM) **Windows Registry Editor Version 5.00** `.reg` files.
- **Import / Export Profiles**: Share or restore custom extension lists as validated JSON profiles.
- **Validation & Safety**: Blocks path traversal, nested keys, invalid characters, and reserved Windows device names (`CON`, `NUL`, `COM1`–`LPT9`); warns on critical extensions (`.exe`, `.dll`, `.sys`, `.lnk`, `.url`, `.msi`) and cross-hive (`HKCU`/`HKLM`) duplicates.
- **Native Performance**: Uses `windows` crate Win32 Registry & COM APIs (`IShellLinkW` / `IPersistFile` for instant shortcuts) and runs scanning, restarts, installation, and UAC prompts off the UI thread so the window stays responsive.

---

## Included 53 Presets

<details>
<summary><b>Click to expand all built-in extensions</b></summary>

- **Languages (18)**: `.py`, `.go`, `.rs`, `.cpp`, `.c`, `.h`, `.hpp`, `.java`, `.cs`, `.kt`, `.swift`, `.zig`, `.rb`, `.php`, `.lua`, `.dart`, `.r`, `.scala`
- **Web (10)**: `.js`, `.ts`, `.jsx`, `.tsx`, `.html`, `.css`, `.scss`, `.vue`, `.svelte`, `.svg`
- **Data & Config (11)**: `.json`, `.xml`, `.yaml`, `.yml`, `.toml`, `.ini`, `.env`, `.csv`, `.sql`, `.graphql`, `.proto`
- **Scripts & DevOps (7)**: `.sh`, `.bat`, `.cmd`, `.ps1`, `.dockerfile`, `.makefile`, `.tf`
- **Docs & Notes (7)**: `.md`, `.mdx`, `.rst`, `.adoc`, `.tex`, `.mmd`, `.log`

</details>

---

## Data Locations

| Purpose | Path |
| :--- | :--- |
| Automatic backups | `%LOCALAPPDATA%\ExplorerNewMenuManager\backups\*.json` |
| User (`HKCU`) templates | `%LOCALAPPDATA%\ExplorerNewMenuManager\Templates\` |
| System (`HKLM`) templates | `%WINDIR%\ShellNew\` *(requires Administrator)* |

---

## Build from Source

### Prerequisites
- Windows 10 or Windows 11 (64-bit)
- Rust toolchain (`stable-x86_64-pc-windows-msvc`)
- Visual Studio Build Tools (**Desktop development with C++** + Windows 10/11 SDK)

### Commands
```powershell
# Run unit & live HKCU registry round-trip tests
cargo test

# Build portable release executable
cargo build --release --bin ExplorerNewMenuManager

# Build standalone WinUI 3 Setup installer (embeds the release executable above)
cargo build --release --features installer --bin ExplorerNewMenuManager-Setup
```

Outputs:
- `target\release\ExplorerNewMenuManager.exe`
- `target\release\ExplorerNewMenuManager-Setup.exe`

---

## Project Structure

```text
.
├── .github/workflows/release.yml   # Automated Windows CI & GitHub Release builder
├── assets/
│   ├── app.ico                     # Multi-resolution Windows icon (16..256 px)
│   └── app_icon.png                # Runtime window/taskbar icon & README logo
├── build.rs                        # Embeds Windows icon & VersionInfo metadata
├── Cargo.toml
├── LICENSE
└── src/
    ├── main.rs                     # Main app entry point
    ├── installer_main.rs           # Standalone WinUI 3 Setup Wizard & Uninstaller
    ├── ui.rs                       # WinUI 3 Fluent Design egui interface
    ├── registry.rs                 # Win32 Registry API wrapper, scanner, planner, verifier
    ├── backup.rs                   # JSON snapshots & UTF-16LE .reg v5.00 exporter
    ├── presets.rs                  # 53 curated templates & 6 starter packs
    ├── profile.rs                  # Validated JSON profile import/export
    ├── explorer.rs                 # SHChangeNotify, Explorer restart, UAC & OS detection
    ├── validation.rs               # Extension, ProgId & filename safety checks
    ├── model.rs                    # Domain models & change plans
    └── error.rs                    # Typed errors (thiserror)
```

---

## Contributing

Contributions, bug reports, and new template presets are welcome! Feel free to open an [issue](https://github.com/jaixmario/explorer-new-menu-manager/issues) or submit a pull request.

If **Explorer New Menu Manager** saved you a trip to `regedit`, consider giving it a ⭐ **star** on GitHub!

---

## License

Licensed under the [MIT License](LICENSE).
