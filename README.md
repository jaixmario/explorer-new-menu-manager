# Explorer New Menu Manager

A lightweight, native Windows desktop application written in **Rust** (`egui` / `eframe` + `windows` crate) for safely managing file types in Windows File Explorer's right-click **New** context menu on **Windows 10** and **Windows 11**.

---

## Features

- **File Extension Manager**: Add, update, enable, disable, and remove custom extensions in Explorer's `New` submenu.
- **53 Built-in Templates + 6 One-Click Starter Packs**: Curated presets across **Languages**, **Web**, **Data & Config**, **Scripts & DevOps**, and **Docs & Notes** (including all 18 core extensions: `.py`, `.go`, `.rs`, `.js`, `.ts`, `.cpp`, `.c`, `.java`, `.json`, `.html`, `.css`, `.xml`, `.yaml`, `.toml`, `.md`, `.sh`, `.bat`, `.ps1`, plus `.jsx`, `.tsx`, `.vue`, `.svelte`, `.scss`, `.svg`, `.h`, `.hpp`, `.cs`, `.kt`, `.swift`, `.zig`, `.rb`, `.php`, `.lua`, `.dart`, `.r`, `.scala`, `.yml`, `.ini`, `.env`, `.csv`, `.sql`, `.graphql`, `.proto`, `.cmd`, `.dockerfile`, `.makefile`, `.tf`, `.mdx`, `.rst`, `.adoc`, `.tex`, `.mmd`, `.log`).
- **One-Click Starter Packs**: Add only the missing extensions from *Web Essentials*, *Systems & Native*, *Backend & App*, *Data & Config*, *Scripts & DevOps*, or *Docs & Notes*.
- **One-Click Windows 11 Association Fix**: Entries missing a ProgId show a **Fix Win11** action button to add a clean, reversible `ENMM.<ext>file` association without touching existing `ShellNew` values.
- **Real Win32 Registry Management**: Uses Microsoft's official `windows` crate directly (`RegOpenKeyExW`, `RegCreateKeyExW`, `RegSetValueExW`, `RegQueryValueExW`, `RegEnumKeyExW`, `RegEnumValueW`, `RegDeleteValueW`, `RegDeleteTreeW`, `RegDeleteKeyW`).
- **HKCU & HKLM Support**:
  - `HKCU\Software\Classes` works with **standard user privileges** (no administrator prompt required).
  - `HKLM\SOFTWARE\Classes` is clearly marked and allows explicit **Relaunch as Administrator** (UAC `runas`) only when needed.
- **NullFile & FileName Template Modes**:
  - `NullFile`: creates an empty file immediately.
  - `FileName`: copies a starter template or user-selected custom file from disk (stored in `%LOCALAPPDATA%\ExplorerNewMenuManager\Templates\` for HKCU or `%WINDIR%\ShellNew\` for HKLM).
- **Windows 10 & Windows 11 Compatibility**:
  - Detects Windows 10 vs Windows 11 (build >= 22000).
  - Scans both direct `.ext\ShellNew` keys and ProgId-scoped `.ext\<ProgId>\ShellNew` keys (used by built-in Windows 11 types like `.txt`).
  - Checks for missing ProgId / `FriendlyTypeName` associations (Windows 11 Explorer may omit entries lacking one) and optionally creates a clean, reversible `ENMM.<ext>file` ProgId **without overwriting existing associations**.
- **Safety & Change Preview**:
  - **Dry-Run Mode**: simulates operations and logs exact actions with zero registry or file writes.
  - **Live Registry Change Preview**: displays every `CREATE KEY`, `SET VALUE`, `DELETE VALUE`, `DELETE KEY`, and `WRITE FILE` operation before applying.
  - **Overwrite Protection**: warns and requires explicit confirmation whenever an existing key, value, or template file would be modified.
  - **Strict Validation**: rejects path traversal, nested keys, reserved Windows device names (`CON`, `PRN`, `NUL`, `COM1`..`LPT9`), invalid characters, and warns on critical extensions (`.exe`, `.dll`, `.sys`, `.lnk`, `.url`, `.msi`).
  - **Duplicate Detection**: highlights entries that exist in both HKCU and HKLM and explains HKCU precedence.
- **Automatic Backups, Undo & `.reg` Export**:
  - Automatically captures full recursive snapshots of every affected key (preserving exact Win32 types: `REG_SZ`, `REG_EXPAND_SZ`, `REG_BINARY`, `REG_DWORD`, `REG_QWORD`, `REG_MULTI_SZ`, `REG_NONE`) and any overwritten template files **before** every mutation.
  - One-click **Undo Last Change** and full historical **Restore**.
  - Automatic rollback if any step fails during apply.
  - Export backups or individual/all entries to valid **Windows Registry Editor Version 5.00** (`.reg`, UTF-16LE with BOM) files.
- **Import / Export Profiles**: Save and share custom extension setups as validated JSON profiles.
- **Explorer Integration**:
  - **Refresh Explorer**: broadcasts `SHChangeNotify(SHCNE_ASSOCCHANGED)` immediately.
  - **Restart Explorer**: safely restarts `explorer.exe` when needed (with confirmation prompt).
  - **Post-Apply Verification**: reads back live registry values and template files after every change to confirm they applied accurately.
- **Modern Native UI**: Light & Dark theme (auto-detects Windows app theme), search & filter chips, sortable table, key/value inspector, backup manager, profiles view, and timestamped audit log. No WebView2 or background service required.

---

## Project Structure

```text
.
├── Cargo.toml
├── README.md
└── src/
    ├── main.rs        # Application entry point & window configuration
    ├── error.rs       # Typed error handling (thiserror)
    ├── model.rs       # Domain types, ChangePlan, SnapshotKey, BackupRecord, profiles
    ├── validation.rs  # Extension, ProgId, display name, filename validation & duplicate checks
    ├── presets.rs     # 18 built-in programming & config templates
    ├── registry.rs    # Win32 Registry API wrapper, scanner, planner, apply/rollback, verifier
    ├── backup.rs      # Persistent JSON backups, template paths, UTF-16LE .reg v5.00 exporter
    ├── profile.rs     # JSON extension profile export & validated import
    ├── explorer.rs    # SHChangeNotify, Explorer restart, UAC elevation, Win10/11 & theme detection
    └── ui.rs          # Native egui interface (5 tabs, inspector, preview & confirmation dialogs)
```

---

## How Disable / Enable Works

Instead of deleting registry data, **Disable** backs up the `ShellNew` key and safely moves all of its values (preserving exact types) to a sibling key named `ShellNew.enmm_disabled`. Explorer immediately ignores it, and clicking **Enable** restores the exact original values back to `ShellNew`.

---

## Data Storage Locations

- **Backups**: `%LOCALAPPDATA%\ExplorerNewMenuManager\backups\*.json`
- **User (HKCU) Templates**: `%LOCALAPPDATA%\ExplorerNewMenuManager\Templates\`
- **System (HKLM) Templates**: `%WINDIR%\ShellNew\` (requires Administrator)

---

## Prerequisites (Windows Build)

1. **Windows 10 or Windows 11** (64-bit)
2. **Rust toolchain** (`stable-x86_64-pc-windows-msvc`):
   ```powershell
   winget install Rustlang.Rustup
   rustup default stable-x86_64-pc-windows-msvc
   ```
3. **Visual Studio Build Tools** with the **Desktop development with C++** workload and Windows 10/11 SDK.

---

## Build & Run Instructions

### Run unit tests
```powershell
cargo test
```

### Run in debug mode
```powershell
cargo run
```

### Build optimized release executable
```powershell
cargo build --release --bin ExplorerNewMenuManager
```

The standalone release binary will be written to:
```text
target\release\ExplorerNewMenuManager.exe
```

### Build the WinUI 3 Installer (`ExplorerNewMenuManager-Setup.exe`)
First build `ExplorerNewMenuManager.exe` in release mode (above), then build the self-contained installer that embeds it:
```powershell
cargo build --release --features installer --bin ExplorerNewMenuManager-Setup
```

The standalone Setup installer will be written to:
```text
target\release\ExplorerNewMenuManager-Setup.exe
```

It asks where to install (defaulting to `%LOCALAPPDATA%\Programs\ExplorerNewMenuManager` for standard users or `C:\Program Files\ExplorerNewMenuManager` when run as Administrator), creates Start Menu & Desktop shortcuts, registers in **Windows Installed Apps** (with a real `Uninstall.exe`), and uses a matching WinUI 3 Dark/Light wizard.

You can copy `ExplorerNewMenuManager.exe` anywhere on your PC and run it directly — no installer, runtime, or background service is required.

---

## Safety & Permissions Notes

- The application runs as a **standard user (`asInvoker`)** by default. It never forces a UAC prompt at launch.
- Use **HKCU** whenever possible for personal extensions; it only affects your user account and requires no admin privileges.
- Switch to **HKLM** only if you need the `New` menu entry available to all Windows users on the machine, then use the **Elevate** button in the header bar when prompted.
- Always keep **Dry-Run** enabled while experimenting with unfamiliar extensions or importing third-party profiles.
- Note on **Windows 11 Context Menu**: Depending on your Windows 11 build, newly added `ShellNew` entries may require pressing **Refresh Explorer** or **Restart Explorer** to appear in the `Right-click -> New` submenu, and should have an associated ProgId (enabled by default in the Add / Templates tab).

---

## License

MIT
