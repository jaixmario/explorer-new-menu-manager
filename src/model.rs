use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const MANAGED_MARKER_VALUE: &str = "ENMM_Managed";
pub const DISABLED_SUBKEY_NAME: &str = "ShellNew.enmm_disabled";
pub const PROGID_PREFIX: &str = "ENMM.";

/// Registry hive scope for ShellNew and file association entries.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum RegistryScope {
    /// Current user (`HKEY_CURRENT_USER\Software\Classes`) - no admin rights required.
    Hkcu,
    /// Local machine (`HKEY_LOCAL_MACHINE\SOFTWARE\Classes`) - requires administrator rights.
    Hklm,
}

impl RegistryScope {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::Hkcu => "HKCU",
            Self::Hklm => "HKLM",
        }
    }

    pub fn classes_subkey(self) -> &'static str {
        match self {
            Self::Hkcu => r"Software\Classes",
            Self::Hklm => r"SOFTWARE\Classes",
        }
    }

    pub fn requires_admin(self) -> bool {
        matches!(self, Self::Hklm)
    }
}

/// Exact Windows Registry value types supported for full fidelity backup/restore and `.reg` export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegValueData {
    /// `REG_SZ` (type 1)
    Sz(String),
    /// `REG_EXPAND_SZ` (type 2)
    ExpandSz(String),
    /// `REG_BINARY` (type 3)
    Binary(Vec<u8>),
    /// `REG_DWORD` (type 4)
    Dword(u32),
    /// `REG_MULTI_SZ` (type 7)
    MultiSz(Vec<String>),
    /// `REG_QWORD` (type 11)
    Qword(u64),
    /// `REG_NONE` (type 0)
    None,
    /// Any other type preserved raw
    Raw { reg_type: u32, bytes: Vec<u8> },
}

impl RegValueData {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Sz(_) => "REG_SZ",
            Self::ExpandSz(_) => "REG_EXPAND_SZ",
            Self::Binary(_) => "REG_BINARY",
            Self::Dword(_) => "REG_DWORD",
            Self::MultiSz(_) => "REG_MULTI_SZ",
            Self::Qword(_) => "REG_QWORD",
            Self::None => "REG_NONE",
            Self::Raw { .. } => "REG_UNKNOWN",
        }
    }

    pub fn display_preview(&self) -> String {
        match self {
            Self::Sz(s) | Self::ExpandSz(s) => {
                if s.is_empty() {
                    "(empty)".to_string()
                } else {
                    format!("\"{}\"", s)
                }
            }
            Self::Binary(b) => {
                let shown: Vec<String> = b.iter().take(12).map(|x| format!("{:02X}", x)).collect();
                if b.len() > 12 {
                    format!("{} ... ({} bytes)", shown.join(" "), b.len())
                } else {
                    shown.join(" ")
                }
            }
            Self::Dword(v) => format!("0x{v:08X} ({v})"),
            Self::Qword(v) => format!("0x{v:016X} ({v})"),
            Self::MultiSz(items) => items.join(" | "),
            Self::None => "(zero-length none)".to_string(),
            Self::Raw { reg_type, bytes } => {
                format!("type={reg_type}, {} bytes", bytes.len())
            }
        }
    }
}

/// Complete recursive snapshot of a registry key, used for exact reversible backups and `.reg` export.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SnapshotKey {
    pub scope: RegistryScope,
    /// Relative to the hive root, e.g. `Software\Classes\.py\ShellNew`
    pub path: String,
    pub existed: bool,
    /// Value name (`""` represents the `(Default)` value) -> value data
    pub values: BTreeMap<String, RegValueData>,
    /// Immediate subkeys preserved recursively
    pub subkeys: BTreeMap<String, SnapshotKey>,
}

impl SnapshotKey {
    pub fn full_path(&self) -> String {
        let hive = match self.scope {
            RegistryScope::Hkcu => "HKEY_CURRENT_USER",
            RegistryScope::Hklm => "HKEY_LOCAL_MACHINE",
        };
        format!(r"{hive}\{}", self.path)
    }
}

/// How Explorer creates the new file from the New menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemplateMode {
    /// Creates an empty file via `NullFile` = `""` (`REG_SZ`).
    NullFile,
    /// Copies a template file via `FileName` = `<path>` (`REG_SZ`).
    FileName,
    /// Writes raw bytes via `Data` (`REG_BINARY`).
    Data,
    /// Executes a command via `Command` (`REG_SZ`).
    Command,
}

impl TemplateMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::NullFile => "NullFile (Empty)",
            Self::FileName => "FileName (Template)",
            Self::Data => "Data (Binary)",
            Self::Command => "Command",
        }
    }
}

/// Health / configuration status shown in the UI for each detected extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistryHealth {
    /// Ready for Windows 10 and Windows 11 New menu.
    Healthy,
    /// Disabled by Explorer New Menu Manager (values safely preserved).
    Disabled,
    /// ShellNew exists, but no ProgId / FriendlyTypeName was found (Windows 11 may hide it).
    MissingAssociation,
    /// FileName points to a template file that does not exist on disk.
    MissingTemplate,
    /// Both HKCU and HKLM define ShellNew for this extension (HKCU overrides HKLM).
    OverriddenByHkcu,
    /// Missing NullFile/FileName/Data/Command trigger value inside ShellNew.
    IncompleteShellNew,
}

impl RegistryHealth {
    pub fn label(self) -> &'static str {
        match self {
            Self::Healthy => "OK",
            Self::Disabled => "Disabled",
            Self::MissingAssociation => "No ProgId (Win11 risk)",
            Self::MissingTemplate => "Missing template",
            Self::OverriddenByHkcu => "Overridden by HKCU",
            Self::IncompleteShellNew => "Incomplete ShellNew",
        }
    }
}

/// Represents a discovered or managed ShellNew entry in Windows Registry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionEntry {
    /// Normalized lowercase extension with leading dot, e.g. `.py`
    pub extension: String,
    /// Display name resolved from ProgId default / FriendlyTypeName / ItemName
    pub display_name: String,
    /// Hive scope where this entry lives
    pub scope: RegistryScope,
    /// Relative key path to the active (or disabled) ShellNew container
    pub shell_new_key_path: String,
    /// Whether this entry is currently enabled (`ShellNew`) or disabled (`ShellNew.enmm_disabled`)
    pub enabled: bool,
    /// Whether this entry was created or managed by Explorer New Menu Manager
    pub managed_by_app: bool,
    /// Active template mode
    pub template_mode: TemplateMode,
    /// Template value (file path for FileName, command string for Command, byte summary for Data, empty for NullFile)
    pub template_value: String,
    /// Whether the extension has a `(Default)` ProgId value in HKCU, HKLM, or HKCR
    pub prog_id: Option<String>,
    /// Where the ProgId came from (e.g. `HKCU`, `HKLM`, `HKCR`, or `None`)
    pub prog_id_source: Option<RegistryScope>,
    /// Whether ShellNew lives under `.ext\<ProgId>\ShellNew` instead of `.ext\ShellNew`
    pub under_prog_id_subkey: bool,
    /// Raw values stored in the ShellNew (or disabled) key
    pub values: BTreeMap<String, RegValueData>,
    /// Computed status / Win11 readiness
    pub health: RegistryHealth,
    /// Detailed explanation notes (e.g. Win11 readiness, duplicate shadow warnings)
    pub notes: Vec<String>,
    /// Whether this extension also exists in the other hive
    pub duplicate_in_other_scope: bool,
    /// Optional ItemName value inside ShellNew
    pub item_name: Option<String>,
}

impl ExtensionEntry {
    pub fn full_shell_new_path(&self) -> String {
        let hive = match self.scope {
            RegistryScope::Hkcu => "HKEY_CURRENT_USER",
            RegistryScope::Hklm => "HKEY_LOCAL_MACHINE",
        };
        format!(r"{hive}\{}", self.shell_new_key_path)
    }

    pub fn unique_id(&self) -> String {
        format!(
            "{}:{}",
            self.scope.short_label(),
            self.shell_new_key_path.to_lowercase()
        )
    }
}

/// Request object for creating or updating a ShellNew entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExtensionConfig {
    pub extension: String,
    pub display_name: String,
    pub scope: RegistryScope,
    pub template_mode: TemplateMode,
    /// Optional custom template content (when creating a template file automatically)
    pub template_content: Option<String>,
    /// Optional existing source file path chosen by the user for FileName mode
    pub custom_template_source: Option<String>,
    /// Explicit template filename (e.g. `template.py`)
    pub template_filename: Option<String>,
    /// Create/associate a ProgId (`ENMM.<ext>file`) if none exists (strongly recommended for Win11)
    pub create_prog_id_if_missing: bool,
    /// Optional custom ProgId name override
    pub custom_prog_id: Option<String>,
    /// Optional ItemName override inside ShellNew
    pub item_name: Option<String>,
    /// Allow overwriting an existing ShellNew key or existing `.ext` default association
    pub allow_overwrite: bool,
}

/// Single atomic registry operation shown in preview and executed safely.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RegistryOp {
    CreateKey {
        scope: RegistryScope,
        path: String,
    },
    SetValue {
        scope: RegistryScope,
        path: String,
        name: String,
        data: RegValueData,
        /// Previous value if it already existed (for overwrite warnings)
        previous: Option<RegValueData>,
    },
    DeleteValue {
        scope: RegistryScope,
        path: String,
        name: String,
    },
    DeleteKeyTree {
        scope: RegistryScope,
        path: String,
    },
    WriteTemplateFile {
        destination: String,
        source_file: Option<String>,
        content: Option<String>,
        overwrites_existing: bool,
    },
    DeleteTemplateFile {
        path: String,
    },
}

impl RegistryOp {
    pub fn is_overwrite(&self) -> bool {
        match self {
            Self::SetValue { previous, .. } => previous.is_some(),
            Self::WriteTemplateFile {
                overwrites_existing,
                ..
            } => *overwrites_existing,
            _ => false,
        }
    }

    pub fn summary(&self) -> String {
        match self {
            Self::CreateKey { scope, path } => {
                format!("CREATE KEY   {}\\{}", scope.short_label(), path)
            }
            Self::SetValue {
                scope,
                path,
                name,
                data,
                previous,
            } => {
                let vname = if name.is_empty() { "(Default)" } else { name };
                let overwrite_tag = if previous.is_some() {
                    " [OVERWRITE]"
                } else {
                    ""
                };
                format!(
                    "SET VALUE    {}\\{} :: {} ({}) = {}{}",
                    scope.short_label(),
                    path,
                    vname,
                    data.type_name(),
                    data.display_preview(),
                    overwrite_tag
                )
            }
            Self::DeleteValue { scope, path, name } => {
                let vname = if name.is_empty() { "(Default)" } else { name };
                format!("DELETE VALUE {}\\{} :: {}", scope.short_label(), path, vname)
            }
            Self::DeleteKeyTree { scope, path } => {
                format!("DELETE KEY   {}\\{}", scope.short_label(), path)
            }
            Self::WriteTemplateFile {
                destination,
                overwrites_existing,
                ..
            } => {
                let tag = if *overwrites_existing {
                    " [OVERWRITE]"
                } else {
                    ""
                };
                format!("WRITE FILE   {}{}", destination, tag)
            }
            Self::DeleteTemplateFile { path } => {
                format!("DELETE FILE  {}", path)
            }
        }
    }
}

/// Complete change plan generated before any modification so users can inspect exact changes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChangePlan {
    pub title: String,
    pub extension: String,
    pub scope: RegistryScope,
    pub operations: Vec<RegistryOp>,
    /// Keys that must be snapshotted before applying the plan
    pub snapshot_targets: Vec<(RegistryScope, String)>,
    /// Warnings (overwrites, duplicates, missing association, etc.)
    pub warnings: Vec<String>,
    /// Whether this plan overwrites existing registry keys or values
    pub has_overwrites: bool,
    /// Requires admin elevation to execute
    pub requires_admin: bool,
}

/// Persistent backup record written before every registry mutation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupRecord {
    pub id: String,
    pub timestamp: DateTime<Utc>,
    pub description: String,
    pub extension: Option<String>,
    pub scope: Option<RegistryScope>,
    pub snapshots: Vec<SnapshotKey>,
    /// Any template files created by this operation (removed during undo)
    pub created_files: Vec<String>,
    /// Original contents of any template files overwritten by this operation
    pub previous_files: BTreeMap<String, Vec<u8>>,
    pub undone: bool,
}

/// Built-in preset template for common programming languages and config formats.
#[derive(Debug, Clone)]
pub struct LanguagePreset {
    pub extension: &'static str,
    pub display_name: &'static str,
    pub category: &'static str,
    pub default_template_filename: &'static str,
    pub starter_content: &'static str,
    pub recommended_mode: TemplateMode,
}

/// Exportable/importable user profile containing custom extension definitions.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtensionProfile {
    pub schema_version: u32,
    pub name: String,
    pub description: String,
    pub exported_at: DateTime<Utc>,
    pub default_scope: RegistryScope,
    pub entries: Vec<ExtensionConfig>,
}

/// Result of post-apply registry verification.
#[derive(Debug, Clone)]
pub struct VerificationReport {
    pub passed: bool,
    pub checks: Vec<(bool, String)>,
}

/// Audit log line shown in the UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditEntry {
    pub timestamp: DateTime<Utc>,
    pub level: AuditLevel,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AuditLevel {
    Info,
    Success,
    Warning,
    Error,
    DryRun,
}

/// Windows OS version metadata for Win10 vs Win11 context menu handling.
#[derive(Debug, Clone)]
pub struct WindowsVersionInfo {
    pub product_name: String,
    pub display_version: String,
    pub build_number: u32,
    pub is_windows_11: bool,
}
