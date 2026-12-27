use crate::error::{AppError, AppResult};
use crate::model::{BackupRecord, RegValueData, RegistryScope, SnapshotKey};
use chrono::Utc;
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// Returns the app's persistent data directory (`%LOCALAPPDATA%\ExplorerNewMenuManager`).
pub fn app_data_dir() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDATA").map(PathBuf::from))
        .unwrap_or_else(std::env::temp_dir);
    base.join("ExplorerNewMenuManager")
}

/// Directory storing timestamped JSON backup records.
pub fn backups_dir() -> PathBuf {
    app_data_dir().join("backups")
}

/// Directory storing user-scoped custom template files (no admin rights needed).
pub fn user_templates_dir() -> PathBuf {
    app_data_dir().join("Templates")
}

/// Directory storing HKLM-scoped template files (`%WINDIR%\ShellNew`).
pub fn system_templates_dir() -> PathBuf {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    PathBuf::from(windir).join("ShellNew")
}

/// Resolves the appropriate template directory for the given registry scope.
pub fn template_dir_for_scope(scope: RegistryScope) -> PathBuf {
    match scope {
        RegistryScope::Hkcu => user_templates_dir(),
        RegistryScope::Hklm => system_templates_dir(),
    }
}

pub fn ensure_app_dirs() -> AppResult<()> {
    fs::create_dir_all(backups_dir())?;
    fs::create_dir_all(user_templates_dir())?;
    Ok(())
}

/// Creates a unique backup ID suitable for filenames.
pub fn generate_backup_id(tag: &str) -> String {
    let ts = Utc::now().format("%Y%m%d_%H%M%S_%3f");
    let clean_tag: String = tag
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .take(24)
        .collect();
    format!("{ts}_{clean_tag}")
}

/// Persists a backup record as formatted JSON inside the backups directory.
pub fn save_backup(record: &BackupRecord) -> AppResult<PathBuf> {
    fs::create_dir_all(backups_dir())?;
    let path = backups_dir().join(format!("{}.json", record.id));
    let json = serde_json::to_string_pretty(record)?;
    fs::write(&path, json)?;
    Ok(path)
}

/// Loads all backup records sorted newest-first.
pub fn load_backups() -> AppResult<Vec<BackupRecord>> {
    let dir = backups_dir();
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut records = Vec::new();
    for entry in fs::read_dir(&dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) == Some("json") {
            if let Ok(text) = fs::read_to_string(&path) {
                if let Ok(record) = serde_json::from_str::<BackupRecord>(&text) {
                    records.push(record);
                }
            }
        }
    }
    records.sort_by(|a, b| b.timestamp.cmp(&a.timestamp));
    Ok(records)
}

/// Marks a backup record as undone (or updates it on disk).
pub fn update_backup(record: &BackupRecord) -> AppResult<()> {
    let path = backups_dir().join(format!("{}.json", record.id));
    let json = serde_json::to_string_pretty(record)?;
    fs::write(path, json)?;
    Ok(())
}

/// Deletes a backup JSON file from disk.
pub fn delete_backup(id: &str) -> AppResult<()> {
    if id.contains('\\') || id.contains('/') || id.contains("..") {
        return Err(AppError::Backup("Invalid backup identifier.".to_string()));
    }
    let path = backups_dir().join(format!("{id}.json"));
    if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

/// Serializes one or more `SnapshotKey` trees into a valid Windows Registry Editor Version 5.00 `.reg` file.
pub fn render_reg_file(snapshots: &[SnapshotKey]) -> String {
    let mut out = String::new();
    out.push_str("Windows Registry Editor Version 5.00\r\n\r\n");
    out.push_str("; Exported by Explorer New Menu Manager\r\n");
    out.push_str(&format!("; Timestamp (UTC): {}\r\n\r\n", Utc::now().to_rfc3339()));

    for key in snapshots {
        render_snapshot_key_into(&mut out, key);
    }
    out
}

fn render_snapshot_key_into(out: &mut String, key: &SnapshotKey) {
    if !key.existed {
        // Negative key syntax deletes the key when imported by regedit
        out.push_str(&format!("[-{}]\r\n\r\n", key.full_path()));
        return;
    }

    out.push_str(&format!("[{}]\r\n", key.full_path()));
    for (name, data) in &key.values {
        let lhs = if name.is_empty() {
            "@".to_string()
        } else {
            format!("\"{}\"", escape_reg_string(name))
        };
        let rhs = format_reg_value(data);
        out.push_str(&format!("{lhs}={rhs}\r\n"));
    }
    out.push_str("\r\n");

    for sub in key.subkeys.values() {
        render_snapshot_key_into(out, sub);
    }
}

fn escape_reg_string(s: &str) -> String {
    let mut escaped = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '\r' => escaped.push_str("\\r"),
            '\n' => escaped.push_str("\\n"),
            _ => escaped.push(ch),
        }
    }
    escaped
}

fn format_hex_bytes(prefix: &str, bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return format!("{prefix}:");
    }
    let hex: Vec<String> = bytes.iter().map(|b| format!("{b:02x}")).collect();
    format!("{prefix}:{}", hex.join(","))
}

fn utf16le_bytes_with_nul(s: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity((s.len() + 1) * 2);
    for unit in s.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn format_reg_value(data: &RegValueData) -> String {
    match data {
        RegValueData::Sz(s) => format!("\"{}\"", escape_reg_string(s)),
        RegValueData::ExpandSz(s) => {
            let bytes = utf16le_bytes_with_nul(s);
            format_hex_bytes("hex(2)", &bytes)
        }
        RegValueData::Binary(bytes) => format_hex_bytes("hex", bytes),
        RegValueData::Dword(v) => format!("dword:{v:08x}"),
        RegValueData::Qword(v) => {
            let bytes = v.to_le_bytes();
            format_hex_bytes("hex(b)", &bytes)
        }
        RegValueData::MultiSz(items) => {
            let mut bytes = Vec::new();
            for item in items {
                bytes.extend_from_slice(&utf16le_bytes_with_nul(item));
            }
            bytes.extend_from_slice(&0u16.to_le_bytes());
            format_hex_bytes("hex(7)", &bytes)
        }
        RegValueData::None => "hex(0):".to_string(),
        RegValueData::Raw { reg_type, bytes } => {
            format_hex_bytes(&format!("hex({reg_type:x})"), bytes)
        }
    }
}

/// Writes a `.reg` file as UTF-16LE with BOM (standard Windows Registry Editor v5.00 encoding).
pub fn write_reg_file_utf16le(path: &Path, content: &str) -> AppResult<()> {
    let mut bytes = Vec::with_capacity(2 + content.len() * 2);
    bytes.extend_from_slice(&[0xFF, 0xFE]); // UTF-16LE BOM
    for unit in content.encode_utf16() {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, bytes)?;
    Ok(())
}

/// Builds a `BackupRecord` with pre-change snapshots and any existing template file contents.
pub fn build_backup_record(
    description: impl Into<String>,
    extension: Option<String>,
    scope: Option<RegistryScope>,
    snapshots: Vec<SnapshotKey>,
    created_files: Vec<String>,
    previous_files: BTreeMap<String, Vec<u8>>,
) -> BackupRecord {
    let tag = extension.as_deref().unwrap_or("batch");
    BackupRecord {
        id: generate_backup_id(tag),
        timestamp: Utc::now(),
        description: description.into(),
        extension,
        scope,
        snapshots,
        created_files,
        previous_files,
        undone: false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_valid_reg_v5_output() {
        let mut values = BTreeMap::new();
        values.insert("".to_string(), RegValueData::Sz("Python File".to_string()));
        values.insert("NullFile".to_string(), RegValueData::Sz(String::new()));
        values.insert("Flags".to_string(), RegValueData::Dword(0x12));
        values.insert(
            "Expand".to_string(),
            RegValueData::ExpandSz("%WINDIR%\\ShellNew\\t.py".to_string()),
        );

        let snap = SnapshotKey {
            scope: RegistryScope::Hkcu,
            path: r"Software\Classes\.py\ShellNew".to_string(),
            existed: true,
            values,
            subkeys: BTreeMap::new(),
        };

        let missing = SnapshotKey {
            scope: RegistryScope::Hkcu,
            path: r"Software\Classes\.nope\ShellNew".to_string(),
            existed: false,
            values: BTreeMap::new(),
            subkeys: BTreeMap::new(),
        };

        let reg = render_reg_file(&[snap, missing]);
        assert!(reg.starts_with("Windows Registry Editor Version 5.00\r\n"));
        assert!(reg.contains(r"[HKEY_CURRENT_USER\Software\Classes\.py\ShellNew]"));
        assert!(reg.contains("@=\"Python File\""));
        assert!(reg.contains("\"NullFile\"=\"\""));
        assert!(reg.contains("\"Flags\"=dword:00000012"));
        assert!(reg.contains("\"Expand\"=hex(2):"));
        assert!(reg.contains(r"[-HKEY_CURRENT_USER\Software\Classes\.nope\ShellNew]"));
    }
}
