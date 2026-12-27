use crate::backup::{build_backup_record, save_backup, template_dir_for_scope};
use crate::error::{AppError, AppResult};
use crate::model::{
    BackupRecord, ChangePlan, DISABLED_SUBKEY_NAME, ExtensionConfig, ExtensionEntry,
    MANAGED_MARKER_VALUE, PROGID_PREFIX, RegValueData, RegistryHealth, RegistryOp, RegistryScope,
    SnapshotKey, TemplateMode, VerificationReport,
};
use crate::validation::{
    default_prog_id_for_extension, is_protected_system_extension, normalize_and_validate_extension,
    validate_display_name, validate_prog_id, validate_template_filename,
};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Platform-specific low-level Win32 Registry API (using the `windows` crate)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod win_reg {
    use super::*;
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Foundation::{
        ERROR_ACCESS_DENIED, ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, ERROR_NO_MORE_ITEMS,
        ERROR_SUCCESS, WIN32_ERROR,
    };
    use windows::Win32::System::Registry::{
        HKEY, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_ENUMERATE_SUB_KEYS,
        KEY_QUERY_VALUE, KEY_READ, KEY_SET_VALUE, KEY_WRITE, REG_BINARY, REG_DWORD, REG_EXPAND_SZ,
        REG_MULTI_SZ, REG_NONE, REG_OPTION_NON_VOLATILE, REG_QWORD, REG_SZ, REG_VALUE_TYPE,
        RegCloseKey, RegCreateKeyExW, RegDeleteKeyW, RegDeleteTreeW, RegDeleteValueW,
        RegEnumKeyExW, RegEnumValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    };
    use windows::core::PCWSTR;

    pub fn scope_root(scope: RegistryScope) -> HKEY {
        match scope {
            RegistryScope::Hkcu => HKEY_CURRENT_USER,
            RegistryScope::Hklm => HKEY_LOCAL_MACHINE,
        }
    }

    pub fn hkcr_root() -> HKEY {
        HKEY_CLASSES_ROOT
    }

    fn to_wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn reg_err(operation: &'static str, path: &str, err: WIN32_ERROR) -> AppError {
        let message = match err {
            ERROR_ACCESS_DENIED => {
                "Access denied. Administrator privileges may be required.".to_string()
            }
            ERROR_FILE_NOT_FOUND => "Registry key or value not found.".to_string(),
            other => format!("Win32 registry status {}", other.0),
        };
        AppError::Registry {
            operation,
            path: path.to_string(),
            code: err.0,
            message,
        }
    }

    struct OwnedKey(HKEY);

    impl Drop for OwnedKey {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                unsafe {
                    let _ = RegCloseKey(self.0);
                }
            }
        }
    }

    fn open_key(root: HKEY, path: &str, access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<Option<OwnedKey>, WIN32_ERROR> {
        let wide = to_wide(path);
        let mut hkey = HKEY::default();
        let status = unsafe { RegOpenKeyExW(root, PCWSTR(wide.as_ptr()), Some(0), access, &mut hkey) };
        if status == ERROR_SUCCESS {
            Ok(Some(OwnedKey(hkey)))
        } else if status == ERROR_FILE_NOT_FOUND {
            Ok(None)
        } else {
            Err(status)
        }
    }

    pub fn key_exists_raw(root: HKEY, path: &str) -> bool {
        matches!(open_key(root, path, KEY_READ), Ok(Some(_)))
    }

    pub fn enum_subkeys_raw(root: HKEY, path: &str) -> AppResult<Vec<String>> {
        let Some(key) = open_key(root, path, KEY_ENUMERATE_SUB_KEYS | KEY_QUERY_VALUE)
            .map_err(|e| reg_err("RegOpenKeyExW", path, e))?
        else {
            return Ok(Vec::new());
        };

        let mut names = Vec::new();
        let mut index = 0u32;
        let mut buf = vec![0u16; 256];

        loop {
            let mut len = buf.len() as u32;
            let status = unsafe {
                RegEnumKeyExW(
                    key.0,
                    index,
                    Some(windows::core::PWSTR(buf.as_mut_ptr())),
                    &mut len,
                    None,
                    None,
                    None,
                    None,
                )
            };
            if status == ERROR_SUCCESS {
                names.push(String::from_utf16_lossy(&buf[..len as usize]));
                index += 1;
            } else if status == ERROR_MORE_DATA {
                buf.resize(buf.len() * 2, 0);
            } else if status == ERROR_NO_MORE_ITEMS {
                break;
            } else {
                return Err(reg_err("RegEnumKeyExW", path, status));
            }
        }
        Ok(names)
    }

    fn decode_utf16_string(bytes: &[u8]) -> String {
        let u16s: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let end = u16s.iter().position(|&c| c == 0).unwrap_or(u16s.len());
        String::from_utf16_lossy(&u16s[..end])
    }

    fn decode_multi_sz(bytes: &[u8]) -> Vec<String> {
        let u16s: Vec<u16> = bytes
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]))
            .collect();
        let mut items = Vec::new();
        let mut start = 0usize;
        for (i, &ch) in u16s.iter().enumerate() {
            if ch == 0 {
                if i > start {
                    items.push(String::from_utf16_lossy(&u16s[start..i]));
                }
                start = i + 1;
            }
        }
        if start < u16s.len() {
            let tail = String::from_utf16_lossy(&u16s[start..]);
            if !tail.is_empty() {
                items.push(tail);
            }
        }
        items
    }

    fn decode_value(val_type: REG_VALUE_TYPE, bytes: &[u8]) -> RegValueData {
        match val_type {
            REG_SZ => RegValueData::Sz(decode_utf16_string(bytes)),
            REG_EXPAND_SZ => RegValueData::ExpandSz(decode_utf16_string(bytes)),
            REG_BINARY => RegValueData::Binary(bytes.to_vec()),
            REG_DWORD if bytes.len() >= 4 => {
                RegValueData::Dword(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            }
            REG_QWORD if bytes.len() >= 8 => RegValueData::Qword(u64::from_le_bytes([
                bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            ])),
            REG_MULTI_SZ => RegValueData::MultiSz(decode_multi_sz(bytes)),
            REG_NONE => RegValueData::None,
            other => RegValueData::Raw {
                reg_type: other.0,
                bytes: bytes.to_vec(),
            },
        }
    }

    pub fn read_value_raw(root: HKEY, path: &str, name: &str) -> AppResult<Option<RegValueData>> {
        let Some(key) =
            open_key(root, path, KEY_QUERY_VALUE).map_err(|e| reg_err("RegOpenKeyExW", path, e))?
        else {
            return Ok(None);
        };

        let name_wide = if name.is_empty() {
            None
        } else {
            Some(to_wide(name))
        };
        let name_ptr = name_wide
            .as_ref()
            .map(|w| PCWSTR(w.as_ptr()))
            .unwrap_or(PCWSTR::null());

        let mut val_type = REG_VALUE_TYPE::default();
        let mut size = 0u32;
        let status =
            unsafe { RegQueryValueExW(key.0, name_ptr, None, Some(&mut val_type), None, Some(&mut size)) };
        if status == ERROR_FILE_NOT_FOUND {
            return Ok(None);
        }
        if status != ERROR_SUCCESS {
            return Err(reg_err("RegQueryValueExW", path, status));
        }

        let mut buf = vec![0u8; size as usize];
        let data_ptr = if size == 0 {
            None
        } else {
            Some(buf.as_mut_ptr())
        };
        let status = unsafe {
            RegQueryValueExW(
                key.0,
                name_ptr,
                None,
                Some(&mut val_type),
                data_ptr,
                Some(&mut size),
            )
        };
        if status != ERROR_SUCCESS {
            return Err(reg_err("RegQueryValueExW", path, status));
        }
        buf.truncate(size as usize);
        Ok(Some(decode_value(val_type, &buf)))
    }

    pub fn enum_values_raw(root: HKEY, path: &str) -> AppResult<BTreeMap<String, RegValueData>> {
        let Some(key) =
            open_key(root, path, KEY_QUERY_VALUE).map_err(|e| reg_err("RegOpenKeyExW", path, e))?
        else {
            return Ok(BTreeMap::new());
        };

        let mut map = BTreeMap::new();
        let mut index = 0u32;
        let mut name_buf = vec![0u16; 256];
        let mut data_buf = vec![0u8; 512];

        loop {
            let mut name_len = name_buf.len() as u32;
            let mut data_len = data_buf.len() as u32;
            let mut val_type = 0u32;

            let status = unsafe {
                RegEnumValueW(
                    key.0,
                    index,
                    Some(windows::core::PWSTR(name_buf.as_mut_ptr())),
                    &mut name_len,
                    None,
                    Some(&mut val_type),
                    Some(data_buf.as_mut_ptr()),
                    Some(&mut data_len),
                )
            };
            if status == ERROR_SUCCESS {
                let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);
                let data = decode_value(REG_VALUE_TYPE(val_type), &data_buf[..data_len as usize]);
                map.insert(name, data);
                index += 1;
            } else if status == ERROR_MORE_DATA {
                if data_len as usize > data_buf.len() {
                    data_buf.resize(data_len as usize, 0);
                } else {
                    name_buf.resize(name_buf.len() * 2, 0);
                }
            } else if status == ERROR_NO_MORE_ITEMS {
                break;
            } else {
                return Err(reg_err("RegEnumValueW", path, status));
            }
        }
        Ok(map)
    }

    pub fn create_key_raw(root: HKEY, path: &str) -> AppResult<()> {
        let wide = to_wide(path);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR(wide.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                None,
                &mut hkey,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(reg_err("RegCreateKeyExW", path, status));
        }
        let _ = OwnedKey(hkey);
        Ok(())
    }

    fn encode_utf16_nul(s: &str) -> Vec<u8> {
        let mut out = Vec::with_capacity((s.len() + 1) * 2);
        for unit in s.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    pub fn set_value_raw(
        root: HKEY,
        path: &str,
        name: &str,
        data: &RegValueData,
    ) -> AppResult<()> {
        let wide_path = to_wide(path);
        let mut hkey = HKEY::default();
        let status = unsafe {
            RegCreateKeyExW(
                root,
                PCWSTR(wide_path.as_ptr()),
                Some(0),
                None,
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut hkey,
                None,
            )
        };
        if status != ERROR_SUCCESS {
            return Err(reg_err("RegCreateKeyExW", path, status));
        }
        let key = OwnedKey(hkey);

        let name_wide = if name.is_empty() {
            None
        } else {
            Some(to_wide(name))
        };
        let name_ptr = name_wide
            .as_ref()
            .map(|w| PCWSTR(w.as_ptr()))
            .unwrap_or(PCWSTR::null());

        let (val_type, owned_bytes): (REG_VALUE_TYPE, Vec<u8>) = match data {
            RegValueData::Sz(s) => (REG_SZ, encode_utf16_nul(s)),
            RegValueData::ExpandSz(s) => (REG_EXPAND_SZ, encode_utf16_nul(s)),
            RegValueData::Binary(b) => (REG_BINARY, b.clone()),
            RegValueData::Dword(v) => (REG_DWORD, v.to_le_bytes().to_vec()),
            RegValueData::Qword(v) => (REG_QWORD, v.to_le_bytes().to_vec()),
            RegValueData::MultiSz(items) => {
                let mut bytes = Vec::new();
                for item in items {
                    bytes.extend_from_slice(&encode_utf16_nul(item));
                }
                bytes.extend_from_slice(&0u16.to_le_bytes());
                (REG_MULTI_SZ, bytes)
            }
            RegValueData::None => (REG_NONE, Vec::new()),
            RegValueData::Raw { reg_type, bytes } => (REG_VALUE_TYPE(*reg_type), bytes.clone()),
        };

        let slice = if owned_bytes.is_empty() {
            None
        } else {
            Some(owned_bytes.as_slice())
        };

        let status = unsafe { RegSetValueExW(key.0, name_ptr, Some(0), val_type, slice) };
        if status != ERROR_SUCCESS {
            return Err(reg_err("RegSetValueExW", path, status));
        }
        Ok(())
    }

    pub fn delete_value_raw(root: HKEY, path: &str, name: &str) -> AppResult<()> {
        let Some(key) =
            open_key(root, path, KEY_SET_VALUE).map_err(|e| reg_err("RegOpenKeyExW", path, e))?
        else {
            return Ok(());
        };
        let name_wide = if name.is_empty() {
            None
        } else {
            Some(to_wide(name))
        };
        let name_ptr = name_wide
            .as_ref()
            .map(|w| PCWSTR(w.as_ptr()))
            .unwrap_or(PCWSTR::null());

        let status = unsafe { RegDeleteValueW(key.0, name_ptr) };
        if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(reg_err("RegDeleteValueW", path, status))
        }
    }

    pub fn delete_key_tree_raw(root: HKEY, path: &str) -> AppResult<()> {
        let wide = to_wide(path);
        let status = unsafe { RegDeleteTreeW(root, PCWSTR(wide.as_ptr())) };
        if status != ERROR_SUCCESS && status != ERROR_FILE_NOT_FOUND {
            return Err(reg_err("RegDeleteTreeW", path, status));
        }
        // RegDeleteTreeW deletes subkeys/values; delete the key itself as well
        let status2 = unsafe { RegDeleteKeyW(root, PCWSTR(wide.as_ptr())) };
        if status2 == ERROR_SUCCESS || status2 == ERROR_FILE_NOT_FOUND {
            Ok(())
        } else {
            Err(reg_err("RegDeleteKeyW", path, status2))
        }
    }

    pub fn snapshot_key_raw(scope: RegistryScope, path: &str) -> AppResult<SnapshotKey> {
        let root = scope_root(scope);
        if !key_exists_raw(root, path) {
            return Ok(SnapshotKey {
                scope,
                path: path.to_string(),
                existed: false,
                values: BTreeMap::new(),
                subkeys: BTreeMap::new(),
            });
        }
        let values = enum_values_raw(root, path)?;
        let subkey_names = enum_subkeys_raw(root, path)?;
        let mut subkeys = BTreeMap::new();
        for name in subkey_names {
            let child_path = format!(r"{path}\{name}");
            subkeys.insert(name, snapshot_key_raw(scope, &child_path)?);
        }
        Ok(SnapshotKey {
            scope,
            path: path.to_string(),
            existed: true,
            values,
            subkeys,
        })
    }

    pub fn restore_snapshot_raw(snapshot: &SnapshotKey) -> AppResult<()> {
        let root = scope_root(snapshot.scope);
        if !snapshot.existed {
            delete_key_tree_raw(root, &snapshot.path)?;
            return Ok(());
        }
        // Replace current key contents with exact snapshot state
        delete_key_tree_raw(root, &snapshot.path)?;
        restore_snapshot_recursive(root, snapshot)
    }

    fn restore_snapshot_recursive(root: HKEY, snapshot: &SnapshotKey) -> AppResult<()> {
        create_key_raw(root, &snapshot.path)?;
        for (name, data) in &snapshot.values {
            set_value_raw(root, &snapshot.path, name, data)?;
        }
        for sub in snapshot.subkeys.values() {
            if sub.existed {
                restore_snapshot_recursive(root, sub)?;
            }
        }
        Ok(())
    }

    pub fn read_hkcr_default_string(subkey: &str) -> Option<String> {
        match read_value_raw(hkcr_root(), subkey, "") {
            Ok(Some(RegValueData::Sz(s))) if !s.trim().is_empty() => Some(s),
            Ok(Some(RegValueData::ExpandSz(s))) if !s.trim().is_empty() => Some(s),
            _ => None,
        }
    }

    pub fn read_hkcr_string(subkey: &str, name: &str) -> Option<String> {
        match read_value_raw(hkcr_root(), subkey, name) {
            Ok(Some(RegValueData::Sz(s))) if !s.trim().is_empty() => Some(s),
            Ok(Some(RegValueData::ExpandSz(s))) if !s.trim().is_empty() => Some(s),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Public cross-platform-safe wrappers (real Win32 on Windows)
// ---------------------------------------------------------------------------

pub fn key_exists(scope: RegistryScope, path: &str) -> bool {
    #[cfg(windows)]
    {
        win_reg::key_exists_raw(win_reg::scope_root(scope), path)
    }
    #[cfg(not(windows))]
    {
        let _ = (scope, path);
        false
    }
}

pub fn read_value(scope: RegistryScope, path: &str, name: &str) -> AppResult<Option<RegValueData>> {
    #[cfg(windows)]
    {
        win_reg::read_value_raw(win_reg::scope_root(scope), path, name)
    }
    #[cfg(not(windows))]
    {
        let _ = (scope, path, name);
        Ok(None)
    }
}

pub fn snapshot_key(scope: RegistryScope, path: &str) -> AppResult<SnapshotKey> {
    #[cfg(windows)]
    {
        win_reg::snapshot_key_raw(scope, path)
    }
    #[cfg(not(windows))]
    {
        Ok(SnapshotKey {
            scope,
            path: path.to_string(),
            existed: false,
            values: BTreeMap::new(),
            subkeys: BTreeMap::new(),
        })
    }
}

pub fn restore_snapshot(snapshot: &SnapshotKey) -> AppResult<()> {
    #[cfg(windows)]
    {
        win_reg::restore_snapshot_raw(snapshot)
    }
    #[cfg(not(windows))]
    {
        let _ = snapshot;
        Ok(())
    }
}

fn read_default_string(scope: RegistryScope, path: &str) -> Option<String> {
    match read_value(scope, path, "") {
        Ok(Some(RegValueData::Sz(s))) if !s.trim().is_empty() => Some(s),
        Ok(Some(RegValueData::ExpandSz(s))) if !s.trim().is_empty() => Some(s),
        _ => None,
    }
}

fn resolve_template_info(values: &BTreeMap<String, RegValueData>) -> (TemplateMode, String, bool) {
    if let Some(RegValueData::Sz(path)) | Some(RegValueData::ExpandSz(path)) =
        values.get("FileName")
    {
        return (TemplateMode::FileName, path.clone(), true);
    }
    if let Some(RegValueData::Sz(cmd)) | Some(RegValueData::ExpandSz(cmd)) = values.get("Command") {
        return (TemplateMode::Command, cmd.clone(), true);
    }
    if let Some(RegValueData::Binary(bytes)) = values.get("Data") {
        return (
            TemplateMode::Data,
            format!("{} bytes", bytes.len()),
            true,
        );
    }
    if values.contains_key("NullFile") {
        return (TemplateMode::NullFile, String::new(), true);
    }
    (TemplateMode::NullFile, String::new(), false)
}

fn resolve_template_disk_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let p = Path::new(trimmed);
    if p.is_absolute() {
        return Some(p.to_path_buf());
    }
    // Check standard Windows ShellNew template folders
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".to_string());
    let win_shellnew = PathBuf::from(&windir).join("ShellNew").join(trimmed);
    if win_shellnew.exists() {
        return Some(win_shellnew);
    }
    if let Ok(appdata) = std::env::var("APPDATA") {
        let user_tpl = PathBuf::from(appdata)
            .join("Microsoft")
            .join("Windows")
            .join("Templates")
            .join(trimmed);
        if user_tpl.exists() {
            return Some(user_tpl);
        }
    }
    Some(win_shellnew)
}

/// Resolves the active ProgId for an extension across HKCU, HKLM, and HKCR.
pub fn detect_prog_id(ext: &str, preferred_scope: RegistryScope) -> (Option<String>, Option<RegistryScope>) {
    let ext_hkcu = format!(r"{}\{ext}", RegistryScope::Hkcu.classes_subkey());
    let ext_hklm = format!(r"{}\{ext}", RegistryScope::Hklm.classes_subkey());

    match preferred_scope {
        RegistryScope::Hkcu => {
            if let Some(pid) = read_default_string(RegistryScope::Hkcu, &ext_hkcu) {
                return (Some(pid), Some(RegistryScope::Hkcu));
            }
            if let Some(pid) = read_default_string(RegistryScope::Hklm, &ext_hklm) {
                return (Some(pid), Some(RegistryScope::Hklm));
            }
        }
        RegistryScope::Hklm => {
            if let Some(pid) = read_default_string(RegistryScope::Hklm, &ext_hklm) {
                return (Some(pid), Some(RegistryScope::Hklm));
            }
            if let Some(pid) = read_default_string(RegistryScope::Hkcu, &ext_hkcu) {
                return (Some(pid), Some(RegistryScope::Hkcu));
            }
        }
    }

    #[cfg(windows)]
    {
        if let Some(pid) = win_reg::read_hkcr_default_string(ext) {
            return (Some(pid), None);
        }
    }
    (None, None)
}

fn resolve_display_name(
    ext: &str,
    prog_id: Option<&str>,
    item_name: Option<&str>,
    scope: RegistryScope,
) -> String {
    if let Some(item) = item_name {
        let t = item.trim();
        if !t.is_empty() && !t.starts_with('@') {
            return t.to_string();
        }
    }

    if let Some(pid) = prog_id {
        let pid_path = format!(r"{}\{pid}", scope.classes_subkey());
        if let Some(name) = read_default_string(scope, &pid_path) {
            return name;
        }
        let other = match scope {
            RegistryScope::Hkcu => RegistryScope::Hklm,
            RegistryScope::Hklm => RegistryScope::Hkcu,
        };
        let other_path = format!(r"{}\{pid}", other.classes_subkey());
        if let Some(name) = read_default_string(other, &other_path) {
            return name;
        }
        #[cfg(windows)]
        {
            if let Some(friendly) = win_reg::read_hkcr_string(pid, "FriendlyTypeName") {
                if !friendly.starts_with('@') {
                    return friendly;
                }
            }
            if let Some(name) = win_reg::read_hkcr_default_string(pid) {
                return name;
            }
        }
    }

    // Fallback readable name derived from extension
    format!("{} File", ext.trim_start_matches('.').to_uppercase())
}

/// Scans both `HKCU\Software\Classes` and `HKLM\SOFTWARE\Classes` for all enabled and disabled `ShellNew` entries.
pub fn scan_all_entries() -> AppResult<Vec<ExtensionEntry>> {
    let mut entries = Vec::new();

    #[cfg(windows)]
    {
        for scope in [RegistryScope::Hkcu, RegistryScope::Hklm] {
            scan_scope(scope, &mut entries)?;
        }
    }

    // Mark duplicates across HKCU vs HKLM
    let hkcu_exts: HashSet<String> = entries
        .iter()
        .filter(|e| e.scope == RegistryScope::Hkcu)
        .map(|e| e.extension.to_lowercase())
        .collect();
    let hklm_exts: HashSet<String> = entries
        .iter()
        .filter(|e| e.scope == RegistryScope::Hklm)
        .map(|e| e.extension.to_lowercase())
        .collect();

    for entry in &mut entries {
        let lower = entry.extension.to_lowercase();
        if entry.scope == RegistryScope::Hkcu && hklm_exts.contains(&lower) {
            entry.duplicate_in_other_scope = true;
            entry
                .notes
                .push("Also defined in HKLM; this HKCU entry takes precedence for your user.".to_string());
        } else if entry.scope == RegistryScope::Hklm && hkcu_exts.contains(&lower) {
            entry.duplicate_in_other_scope = true;
            if entry.enabled {
                entry.health = RegistryHealth::OverriddenByHkcu;
            }
            entry
                .notes
                .push("Overridden by an HKCU entry for the current user.".to_string());
        }
    }

    entries.sort_by(|a, b| {
        a.extension
            .to_lowercase()
            .cmp(&b.extension.to_lowercase())
            .then_with(|| a.scope.cmp(&b.scope))
            .then_with(|| b.enabled.cmp(&a.enabled))
    });

    Ok(entries)
}

#[cfg(windows)]
fn scan_scope(scope: RegistryScope, out: &mut Vec<ExtensionEntry>) -> AppResult<()> {
    let root = win_reg::scope_root(scope);
    let classes = scope.classes_subkey();
    let subkeys = win_reg::enum_subkeys_raw(root, classes)?;

    for name in subkeys {
        if !name.starts_with('.') || name.len() < 2 {
            continue;
        }
        let ext = name.to_lowercase();
        let ext_path = format!(r"{classes}\{name}");

        // Direct .ext\ShellNew and .ext\ShellNew.enmm_disabled
        for (sub_name, enabled) in [("ShellNew", true), (DISABLED_SUBKEY_NAME, false)] {
            let candidate = format!(r"{ext_path}\{sub_name}");
            if win_reg::key_exists_raw(root, &candidate) {
                if let Some(entry) =
                    build_entry(scope, &ext, &candidate, enabled, false)?
                {
                    out.push(entry);
                }
            }
        }

        // Also check .ext\<ProgId>\ShellNew (used by Windows 11 for built-in types like .txt\txtfilelegacy\ShellNew)
        if let Ok(children) = win_reg::enum_subkeys_raw(root, &ext_path) {
            for child in children {
                if child.eq_ignore_ascii_case("ShellNew")
                    || child.eq_ignore_ascii_case(DISABLED_SUBKEY_NAME)
                    || child.eq_ignore_ascii_case("OpenWithProgids")
                    || child.eq_ignore_ascii_case("OpenWithList")
                    || child.eq_ignore_ascii_case("PersistentHandler")
                {
                    continue;
                }
                for (sub_name, enabled) in [("ShellNew", true), (DISABLED_SUBKEY_NAME, false)] {
                    let candidate = format!(r"{ext_path}\{child}\{sub_name}");
                    if win_reg::key_exists_raw(root, &candidate) {
                        if let Some(entry) =
                            build_entry(scope, &ext, &candidate, enabled, true)?
                        {
                            out.push(entry);
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

#[cfg(windows)]
fn build_entry(
    scope: RegistryScope,
    ext: &str,
    shell_new_path: &str,
    enabled: bool,
    under_prog_id_subkey: bool,
) -> AppResult<Option<ExtensionEntry>> {
    let root = win_reg::scope_root(scope);
    let values = win_reg::enum_values_raw(root, shell_new_path)?;
    let (template_mode, template_value, has_trigger) = resolve_template_info(&values);

    let managed_by_app = values.contains_key(MANAGED_MARKER_VALUE);
    let item_name = match values.get("ItemName") {
        Some(RegValueData::Sz(s)) | Some(RegValueData::ExpandSz(s)) => Some(s.clone()),
        _ => None,
    };

    let (prog_id, prog_id_source) = detect_prog_id(ext, scope);
    let display_name = resolve_display_name(ext, prog_id.as_deref(), item_name.as_deref(), scope);

    let mut notes = Vec::new();
    let health = if !enabled {
        notes.push("Disabled safely. Original ShellNew values are preserved and can be re-enabled anytime.".to_string());
        RegistryHealth::Disabled
    } else if !has_trigger {
        notes.push("ShellNew key has no NullFile, FileName, Data, or Command value.".to_string());
        RegistryHealth::IncompleteShellNew
    } else if template_mode == TemplateMode::FileName {
        if let Some(disk_path) = resolve_template_disk_path(&template_value) {
            if !disk_path.exists() {
                notes.push(format!("Template file not found on disk: {}", disk_path.display()));
                RegistryHealth::MissingTemplate
            } else if prog_id.is_none() {
                notes.push("No ProgId association detected. On Windows 11, Explorer may hide items without a ProgId or FriendlyTypeName.".to_string());
                RegistryHealth::MissingAssociation
            } else {
                RegistryHealth::Healthy
            }
        } else {
            notes.push("FileName value is empty.".to_string());
            RegistryHealth::MissingTemplate
        }
    } else if prog_id.is_none() {
        notes.push("No ProgId association detected. On Windows 11, Explorer may hide items without a ProgId or FriendlyTypeName.".to_string());
        RegistryHealth::MissingAssociation
    } else {
        RegistryHealth::Healthy
    };

    if under_prog_id_subkey {
        notes.push("Defined inside a ProgId-scoped ShellNew subkey (common on Windows 11 built-in types).".to_string());
    }
    if managed_by_app {
        notes.push("Created/managed by Explorer New Menu Manager.".to_string());
    }

    Ok(Some(ExtensionEntry {
        extension: ext.to_string(),
        display_name,
        scope,
        shell_new_key_path: shell_new_path.to_string(),
        enabled,
        managed_by_app,
        template_mode,
        template_value,
        prog_id,
        prog_id_source,
        under_prog_id_subkey,
        values,
        health,
        notes,
        duplicate_in_other_scope: false,
        item_name,
    }))
}

/// Builds a complete, inspectable `ChangePlan` for adding or updating a ShellNew entry.
/// Does NOT modify the registry or filesystem.
pub fn build_add_plan(config: &ExtensionConfig) -> AppResult<ChangePlan> {
    let ext = normalize_and_validate_extension(&config.extension)?;
    let display_name = validate_display_name(&config.display_name)?;
    let scope = config.scope;
    let classes = scope.classes_subkey();

    let ext_key = format!(r"{classes}\{ext}");
    let shell_new_key = format!(r"{ext_key}\ShellNew");
    let disabled_key = format!(r"{ext_key}\{DISABLED_SUBKEY_NAME}");

    let mut ops = Vec::new();
    let mut snapshot_targets = vec![
        (scope, shell_new_key.clone()),
        (scope, disabled_key.clone()),
        (scope, ext_key.clone()),
    ];
    let mut warnings = Vec::new();

    if is_protected_system_extension(&ext) {
        warnings.push(format!(
            "'{ext}' is a critical system/executable extension. Modifying it is generally discouraged."
        ));
    }

    let existing_ext_default = read_value(scope, &ext_key, "")?;
    let (detected_prog_id, _) = detect_prog_id(&ext, scope);
    let mut has_overwrites = false;

    // Decide ProgId strategy without ever clobbering existing associations unexpectedly
    let target_prog_id: Option<String> = if let Some(ref custom) = config.custom_prog_id {
        if !custom.trim().is_empty() {
            Some(validate_prog_id(custom)?)
        } else {
            None
        }
    } else if config.create_prog_id_if_missing {
        if detected_prog_id.is_none() {
            Some(default_prog_id_for_extension(&ext))
        } else {
            None
        }
    } else {
        None
    };

    if !key_exists(scope, &ext_key) {
        ops.push(RegistryOp::CreateKey {
            scope,
            path: ext_key.clone(),
        });
    }

    if let Some(ref pid) = target_prog_id {
        let pid_key = format!(r"{classes}\{pid}");
        snapshot_targets.push((scope, pid_key.clone()));

        let prev_default = existing_ext_default.clone();
        let will_overwrite_assoc = prev_default
            .as_ref()
            .is_some_and(|v| !matches!(v, RegValueData::Sz(s) if s == pid));

        if will_overwrite_assoc {
            has_overwrites = true;
            warnings.push(format!(
                "Existing association on '{ext}' ({}) will be replaced with '{pid}'.",
                prev_default
                    .as_ref()
                    .map(|v| v.display_preview())
                    .unwrap_or_default()
            ));
        }

        if prev_default.as_ref() != Some(&RegValueData::Sz(pid.clone())) {
            ops.push(RegistryOp::SetValue {
                scope,
                path: ext_key.clone(),
                name: String::new(),
                data: RegValueData::Sz(pid.clone()),
                previous: prev_default,
            });
        }

        if !key_exists(scope, &pid_key) {
            ops.push(RegistryOp::CreateKey {
                scope,
                path: pid_key.clone(),
            });
        }

        let prev_pid_name = read_value(scope, &pid_key, "")?;
        if let Some(ref prev) = prev_pid_name {
            if prev != &RegValueData::Sz(display_name.clone()) {
                has_overwrites = true;
                warnings.push(format!(
                    "Existing display name on ProgId '{pid}' will be changed from {} to \"{display_name}\".",
                    prev.display_preview()
                ));
            }
        }
        ops.push(RegistryOp::SetValue {
            scope,
            path: pid_key.clone(),
            name: String::new(),
            data: RegValueData::Sz(display_name.clone()),
            previous: prev_pid_name,
        });

        let prev_marker = read_value(scope, &pid_key, MANAGED_MARKER_VALUE)?;
        ops.push(RegistryOp::SetValue {
            scope,
            path: pid_key,
            name: MANAGED_MARKER_VALUE.to_string(),
            data: RegValueData::Dword(1),
            previous: prev_marker,
        });
    } else if detected_prog_id.is_none() {
        warnings.push(
            "No ProgId exists for this extension. On Windows 11, Explorer may not display it in the New menu until a ProgId is associated."
                .to_string(),
        );
    }

    // Check existing ShellNew key
    let shell_new_existed = key_exists(scope, &shell_new_key);
    if shell_new_existed {
        warnings.push(format!(
            "A ShellNew key already exists at '{}\\{shell_new_key}'. Existing values will be backed up before modification.",
            scope.short_label()
        ));
    }
    ops.push(RegistryOp::CreateKey {
        scope,
        path: shell_new_key.clone(),
    });

    // Clear disabled sibling if re-adding
    if key_exists(scope, &disabled_key) {
        ops.push(RegistryOp::DeleteKeyTree {
            scope,
            path: disabled_key,
        });
    }

    // Remove conflicting trigger values so the selected mode is unambiguous
    let existing_null = read_value(scope, &shell_new_key, "NullFile")?;
    let existing_file = read_value(scope, &shell_new_key, "FileName")?;
    let existing_data = read_value(scope, &shell_new_key, "Data")?;
    let existing_cmd = read_value(scope, &shell_new_key, "Command")?;

    match config.template_mode {
        TemplateMode::NullFile => {
            if existing_file.is_some() {
                has_overwrites = true;
                ops.push(RegistryOp::DeleteValue {
                    scope,
                    path: shell_new_key.clone(),
                    name: "FileName".to_string(),
                });
            }
            if existing_data.is_some() {
                has_overwrites = true;
                ops.push(RegistryOp::DeleteValue {
                    scope,
                    path: shell_new_key.clone(),
                    name: "Data".to_string(),
                });
            }
            if existing_cmd.is_some() {
                has_overwrites = true;
                ops.push(RegistryOp::DeleteValue {
                    scope,
                    path: shell_new_key.clone(),
                    name: "Command".to_string(),
                });
            }
            if existing_null.is_some() {
                has_overwrites = true;
            }
            ops.push(RegistryOp::SetValue {
                scope,
                path: shell_new_key.clone(),
                name: "NullFile".to_string(),
                data: RegValueData::Sz(String::new()),
                previous: existing_null,
            });
        }
        TemplateMode::FileName => {
            let tpl_dir = template_dir_for_scope(scope);
            let default_fname = format!("template{ext}");
            let fname = match &config.template_filename {
                Some(f) if !f.trim().is_empty() => validate_template_filename(f)?,
                _ => {
                    if let Some(ref src) = config.custom_template_source {
                        let p = Path::new(src);
                        let name = p
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or(&default_fname);
                        validate_template_filename(name)?
                    } else {
                        validate_template_filename(&default_fname)?
                    }
                }
            };
            let destination = tpl_dir.join(&fname);
            let dest_str = destination.to_string_lossy().to_string();
            let file_exists = destination.exists();

            if file_exists {
                has_overwrites = true;
                warnings.push(format!(
                    "Template file '{dest_str}' already exists and will be overwritten (backed up first)."
                ));
            }

            if let Some(ref src) = config.custom_template_source {
                if !Path::new(src).is_file() {
                    return Err(AppError::Validation(format!(
                        "Selected template source file does not exist: {src}"
                    )));
                }
            }

            ops.push(RegistryOp::WriteTemplateFile {
                destination: dest_str.clone(),
                source_file: config.custom_template_source.clone(),
                content: config.template_content.clone(),
                overwrites_existing: file_exists,
            });

            if existing_null.is_some() {
                has_overwrites = true;
                ops.push(RegistryOp::DeleteValue {
                    scope,
                    path: shell_new_key.clone(),
                    name: "NullFile".to_string(),
                });
            }
            if existing_data.is_some() {
                has_overwrites = true;
                ops.push(RegistryOp::DeleteValue {
                    scope,
                    path: shell_new_key.clone(),
                    name: "Data".to_string(),
                });
            }
            if existing_cmd.is_some() {
                has_overwrites = true;
                ops.push(RegistryOp::DeleteValue {
                    scope,
                    path: shell_new_key.clone(),
                    name: "Command".to_string(),
                });
            }
            if existing_file.is_some() {
                has_overwrites = true;
            }

            // HKLM stores bare filename relative to %WINDIR%\ShellNew; HKCU stores full absolute path for reliability
            let reg_filename_value = match scope {
                RegistryScope::Hklm => fname,
                RegistryScope::Hkcu => dest_str,
            };

            ops.push(RegistryOp::SetValue {
                scope,
                path: shell_new_key.clone(),
                name: "FileName".to_string(),
                data: RegValueData::Sz(reg_filename_value),
                previous: existing_file,
            });
        }
        other => {
            return Err(AppError::Validation(format!(
                "Creating new entries with mode '{}' is not supported directly; use NullFile or FileName.",
                other.label()
            )));
        }
    }

    // Optional ItemName
    if let Some(ref item) = config.item_name {
        let trimmed = item.trim();
        if !trimmed.is_empty() {
            let prev = read_value(scope, &shell_new_key, "ItemName")?;
            if prev.is_some() {
                has_overwrites = true;
            }
            ops.push(RegistryOp::SetValue {
                scope,
                path: shell_new_key.clone(),
                name: "ItemName".to_string(),
                data: RegValueData::Sz(trimmed.to_string()),
                previous: prev,
            });
        }
    }

    // Mark as managed by Explorer New Menu Manager
    let prev_marker = read_value(scope, &shell_new_key, MANAGED_MARKER_VALUE)?;
    ops.push(RegistryOp::SetValue {
        scope,
        path: shell_new_key,
        name: MANAGED_MARKER_VALUE.to_string(),
        data: RegValueData::Dword(1),
        previous: prev_marker,
    });

    // Check if opposite scope also has this extension
    let other_scope = match scope {
        RegistryScope::Hkcu => RegistryScope::Hklm,
        RegistryScope::Hklm => RegistryScope::Hkcu,
    };
    let other_shell_new = format!(r"{}\{ext}\ShellNew", other_scope.classes_subkey());
    if key_exists(other_scope, &other_shell_new) {
        if scope == RegistryScope::Hkcu {
            warnings.push(format!(
                "'{ext}' also exists in HKLM. This HKCU entry will override it for your user account."
            ));
        } else {
            warnings.push(format!(
                "'{ext}' also exists in HKCU. The HKCU entry will take precedence over HKLM for your user account."
            ));
        }
    }

    Ok(ChangePlan {
        title: format!("Add/Update {ext} ({})", scope.short_label()),
        extension: ext,
        scope,
        operations: ops,
        snapshot_targets,
        warnings,
        has_overwrites: has_overwrites || shell_new_existed,
        requires_admin: scope.requires_admin(),
    })
}

/// Builds a reversible `ChangePlan` to disable or re-enable an existing `ShellNew` entry.
pub fn build_toggle_plan(entry: &ExtensionEntry, enable: bool) -> AppResult<ChangePlan> {
    let scope = entry.scope;
    let current_path = entry.shell_new_key_path.clone();

    let parent_path = current_path
        .rsplit_once('\\')
        .map(|(p, _)| p.to_string())
        .ok_or_else(|| AppError::Validation("Invalid ShellNew registry path.".to_string()))?;

    let target_path = if enable {
        format!(r"{parent_path}\ShellNew")
    } else {
        format!(r"{parent_path}\{DISABLED_SUBKEY_NAME}")
    };

    if entry.enabled == enable {
        return Err(AppError::Validation(format!(
            "'{}' is already {}.",
            entry.extension,
            if enable { "enabled" } else { "disabled" }
        )));
    }

    let mut ops = Vec::new();
    let mut warnings = Vec::new();

    if key_exists(scope, &target_path) {
        warnings.push(format!(
            "Target key '{}\\{target_path}' already exists and will be replaced.",
            scope.short_label()
        ));
        ops.push(RegistryOp::DeleteKeyTree {
            scope,
            path: target_path.clone(),
        });
    }

    ops.push(RegistryOp::CreateKey {
        scope,
        path: target_path.clone(),
    });

    for (name, data) in &entry.values {
        ops.push(RegistryOp::SetValue {
            scope,
            path: target_path.clone(),
            name: name.clone(),
            data: data.clone(),
            previous: None,
        });
    }

    ops.push(RegistryOp::DeleteKeyTree {
        scope,
        path: current_path.clone(),
    });

    Ok(ChangePlan {
        title: format!(
            "{} {} ({})",
            if enable { "Enable" } else { "Disable" },
            entry.extension,
            scope.short_label()
        ),
        extension: entry.extension.clone(),
        scope,
        operations: ops,
        snapshot_targets: vec![(scope, current_path), (scope, target_path)],
        warnings,
        has_overwrites: false,
        requires_admin: scope.requires_admin(),
    })
}

/// Builds a `ChangePlan` to remove a ShellNew entry (and any ENMM-owned ProgId if unused).
pub fn build_remove_plan(entry: &ExtensionEntry) -> AppResult<ChangePlan> {
    let scope = entry.scope;
    let mut ops = Vec::new();
    let mut snapshot_targets = vec![(scope, entry.shell_new_key_path.clone())];
    let mut warnings = Vec::new();

    if !entry.managed_by_app {
        warnings.push(format!(
            "'{}' was NOT created by Explorer New Menu Manager. Removing it will be backed up so you can restore it anytime.",
            entry.extension
        ));
    }

    ops.push(RegistryOp::DeleteKeyTree {
        scope,
        path: entry.shell_new_key_path.clone(),
    });

    // Clean up matching ENMM-owned ProgId if the extension points exclusively to it
    let ext_key = format!(r"{}\{}", scope.classes_subkey(), entry.extension);
    if let Some(pid) = read_default_string(scope, &ext_key) {
        if pid.starts_with(PROGID_PREFIX) {
            let pid_key = format!(r"{}\{pid}", scope.classes_subkey());
            let owned = read_value(scope, &pid_key, MANAGED_MARKER_VALUE)?.is_some();
            if owned {
                snapshot_targets.push((scope, ext_key.clone()));
                snapshot_targets.push((scope, pid_key.clone()));
                ops.push(RegistryOp::DeleteValue {
                    scope,
                    path: ext_key,
                    name: String::new(),
                });
                ops.push(RegistryOp::DeleteKeyTree {
                    scope,
                    path: pid_key,
                });
            }
        }
    }

    Ok(ChangePlan {
        title: format!("Remove {} ({})", entry.extension, scope.short_label()),
        extension: entry.extension.clone(),
        scope,
        operations: ops,
        snapshot_targets,
        warnings,
        has_overwrites: !entry.managed_by_app,
        requires_admin: scope.requires_admin(),
    })
}

/// Applies a `ChangePlan` atomically:
/// 1. If `dry_run` is true, performs zero writes and returns `Ok(None)`.
/// 2. Checks elevation if HKLM is touched.
/// 3. Captures exact recursive snapshots of every affected key AND any overwritten template files.
/// 4. Persists the backup JSON BEFORE any write.
/// 5. Executes each operation; if anything fails, automatically rolls back to the snapshot!
pub fn apply_plan(plan: &ChangePlan, dry_run: bool, is_elevated: bool) -> AppResult<Option<BackupRecord>> {
    if dry_run {
        return Ok(None);
    }

    if plan.requires_admin && !is_elevated {
        return Err(AppError::ElevationRequired(format!(
            "modifying {} entries for '{}'",
            plan.scope.short_label(),
            plan.extension
        )));
    }

    // Deduplicate snapshot targets
    let mut seen = HashSet::new();
    let mut snapshots = Vec::new();
    for (scope, path) in &plan.snapshot_targets {
        let key = format!("{}:{}", scope.short_label(), path.to_lowercase());
        if seen.insert(key) {
            snapshots.push(snapshot_key(*scope, path)?);
        }
    }

    // Snapshot any template files that might be created or overwritten
    let mut created_files = Vec::new();
    let mut previous_files = BTreeMap::new();
    for op in &plan.operations {
        if let RegistryOp::WriteTemplateFile { destination, .. } = op {
            let p = Path::new(destination);
            if p.exists() {
                let bytes = fs::read(p)?;
                previous_files.insert(destination.clone(), bytes);
            } else {
                created_files.push(destination.clone());
            }
        }
    }

    let backup = build_backup_record(
        plan.title.clone(),
        Some(plan.extension.clone()),
        Some(plan.scope),
        snapshots.clone(),
        created_files.clone(),
        previous_files.clone(),
    );
    save_backup(&backup)?;

    let exec_result = execute_ops(&plan.operations);
    if let Err(err) = exec_result {
        // Attempt full automatic rollback
        let _ = rollback_backup(&backup);
        return Err(AppError::RolledBack(err.to_string()));
    }

    Ok(Some(backup))
}

#[cfg(windows)]
fn execute_ops(ops: &[RegistryOp]) -> AppResult<()> {
    for op in ops {
        match op {
            RegistryOp::CreateKey { scope, path } => {
                win_reg::create_key_raw(win_reg::scope_root(*scope), path)?;
            }
            RegistryOp::SetValue {
                scope,
                path,
                name,
                data,
                ..
            } => {
                win_reg::set_value_raw(win_reg::scope_root(*scope), path, name, data)?;
            }
            RegistryOp::DeleteValue { scope, path, name } => {
                win_reg::delete_value_raw(win_reg::scope_root(*scope), path, name)?;
            }
            RegistryOp::DeleteKeyTree { scope, path } => {
                win_reg::delete_key_tree_raw(win_reg::scope_root(*scope), path)?;
            }
            RegistryOp::WriteTemplateFile {
                destination,
                source_file,
                content,
                ..
            } => {
                let dest = Path::new(destination);
                if let Some(parent) = dest.parent() {
                    fs::create_dir_all(parent)?;
                }
                if let Some(src) = source_file {
                    fs::copy(src, dest)?;
                } else {
                    fs::write(dest, content.as_deref().unwrap_or(""))?;
                }
            }
            RegistryOp::DeleteTemplateFile { path } => {
                let p = Path::new(path);
                if p.exists() {
                    fs::remove_file(p)?;
                }
            }
        }
    }
    Ok(())
}

#[cfg(not(windows))]
fn execute_ops(_ops: &[RegistryOp]) -> AppResult<()> {
    Err(AppError::Explorer(
        "Registry modifications are only available on Windows.".to_string(),
    ))
}

/// Restores all registry keys and template files saved in a `BackupRecord`.
pub fn rollback_backup(backup: &BackupRecord) -> AppResult<()> {
    for snap in &backup.snapshots {
        restore_snapshot(snap)?;
    }
    for file in &backup.created_files {
        let p = Path::new(file);
        if p.exists() {
            let _ = fs::remove_file(p);
        }
    }
    for (file, bytes) in &backup.previous_files {
        let p = Path::new(file);
        if let Some(parent) = p.parent() {
            let _ = fs::create_dir_all(parent);
        }
        fs::write(p, bytes)?;
    }
    Ok(())
}

/// Verifies directly against the live Windows Registry & filesystem that a `ChangePlan` took effect.
pub fn verify_plan(plan: &ChangePlan) -> VerificationReport {
    let mut checks = Vec::new();
    let mut all_ok = true;

    for op in &plan.operations {
        match op {
            RegistryOp::CreateKey { scope, path } => {
                let ok = key_exists(*scope, path);
                if !ok {
                    all_ok = false;
                }
                checks.push((
                    ok,
                    format!(
                        "Key {}\\{path} {}",
                        scope.short_label(),
                        if ok { "exists" } else { "MISSING" }
                    ),
                ));
            }
            RegistryOp::SetValue {
                scope,
                path,
                name,
                data,
                ..
            } => {
                let actual = read_value(*scope, path, name).ok().flatten();
                let ok = actual.as_ref() == Some(data);
                if !ok {
                    all_ok = false;
                }
                let vname = if name.is_empty() { "(Default)" } else { name };
                checks.push((
                    ok,
                    format!(
                        "Value {}\\{path}::{vname} {}",
                        scope.short_label(),
                        if ok { "matches expected data" } else { "MISMATCH" }
                    ),
                ));
            }
            RegistryOp::DeleteValue { scope, path, name } => {
                let ok = read_value(*scope, path, name).ok().flatten().is_none();
                if !ok {
                    all_ok = false;
                }
                let vname = if name.is_empty() { "(Default)" } else { name };
                checks.push((
                    ok,
                    format!(
                        "Value {}\\{path}::{vname} {}",
                        scope.short_label(),
                        if ok { "removed" } else { "STILL EXISTS" }
                    ),
                ));
            }
            RegistryOp::DeleteKeyTree { scope, path } => {
                let ok = !key_exists(*scope, path);
                if !ok {
                    all_ok = false;
                }
                checks.push((
                    ok,
                    format!(
                        "Key {}\\{path} {}",
                        scope.short_label(),
                        if ok { "removed" } else { "STILL EXISTS" }
                    ),
                ));
            }
            RegistryOp::WriteTemplateFile { destination, .. } => {
                let ok = Path::new(destination).is_file();
                if !ok {
                    all_ok = false;
                }
                checks.push((
                    ok,
                    format!(
                        "Template file {destination} {}",
                        if ok { "present" } else { "MISSING" }
                    ),
                ));
            }
            RegistryOp::DeleteTemplateFile { path } => {
                let ok = !Path::new(path).exists();
                if !ok {
                    all_ok = false;
                }
                checks.push((
                    ok,
                    format!(
                        "Template file {path} {}",
                        if ok { "removed" } else { "STILL EXISTS" }
                    ),
                ));
            }
        }
    }

    VerificationReport {
        passed: all_ok,
        checks,
    }
}

/// Builds a safe, minimal `ChangePlan` to add a missing ProgId association for Windows 11 compatibility.
pub fn build_fix_association_plan(entry: &ExtensionEntry) -> AppResult<ChangePlan> {
    let scope = entry.scope;
    let classes = scope.classes_subkey();
    let ext_key = format!(r"{classes}\{}", entry.extension);
    let pid = default_prog_id_for_extension(&entry.extension);
    let pid_key = format!(r"{classes}\{pid}");
    let display_name = if entry.display_name.trim().is_empty() {
        format!("{} File", entry.extension.trim_start_matches('.').to_uppercase())
    } else {
        entry.display_name.clone()
    };

    let prev_default = read_value(scope, &ext_key, "")?;
    let mut ops = Vec::new();
    let mut warnings = Vec::new();
    let mut has_overwrites = false;

    if !key_exists(scope, &ext_key) {
        ops.push(RegistryOp::CreateKey {
            scope,
            path: ext_key.clone(),
        });
    }
    if let Some(ref prev) = prev_default {
        if prev != &RegValueData::Sz(pid.clone()) {
            has_overwrites = true;
            warnings.push(format!(
                "Existing association {} will be replaced with '{pid}'.",
                prev.display_preview()
            ));
        }
    }
    ops.push(RegistryOp::SetValue {
        scope,
        path: ext_key.clone(),
        name: String::new(),
        data: RegValueData::Sz(pid.clone()),
        previous: prev_default,
    });
    if !key_exists(scope, &pid_key) {
        ops.push(RegistryOp::CreateKey {
            scope,
            path: pid_key.clone(),
        });
    }
    let prev_name = read_value(scope, &pid_key, "")?;
    ops.push(RegistryOp::SetValue {
        scope,
        path: pid_key.clone(),
        name: String::new(),
        data: RegValueData::Sz(display_name),
        previous: prev_name,
    });
    let prev_marker = read_value(scope, &pid_key, MANAGED_MARKER_VALUE)?;
    ops.push(RegistryOp::SetValue {
        scope,
        path: pid_key.clone(),
        name: MANAGED_MARKER_VALUE.to_string(),
        data: RegValueData::Dword(1),
        previous: prev_marker,
    });

    Ok(ChangePlan {
        title: format!("Fix Win11 Association for {} ({})", entry.extension, scope.short_label()),
        extension: entry.extension.clone(),
        scope,
        operations: ops,
        snapshot_targets: vec![(scope, ext_key), (scope, pid_key)],
        warnings,
        has_overwrites,
        requires_admin: scope.requires_admin(),
    })
}

/// Captures snapshots for exporting an entry (ShellNew + optional ENMM ProgId) to a `.reg` file.
pub fn snapshot_entry_for_export(entry: &ExtensionEntry) -> AppResult<Vec<SnapshotKey>> {
    let mut snaps = vec![snapshot_key(entry.scope, &entry.shell_new_key_path)?];
    if let Some(ref pid) = entry.prog_id {
        if pid.starts_with(PROGID_PREFIX) {
            let ext_key = format!(r"{}\{}", entry.scope.classes_subkey(), entry.extension);
            let pid_key = format!(r"{}\{pid}", entry.scope.classes_subkey());
            snaps.push(snapshot_key(entry.scope, &ext_key)?);
            snaps.push(snapshot_key(entry.scope, &pid_key)?);
        }
    }
    Ok(snaps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backup::delete_backup;

    #[test]
    fn dry_run_performs_no_registry_writes() {
        let ext = ".enmm_dryrun_test";
        let cfg = ExtensionConfig {
            extension: ext.to_string(),
            display_name: "ENMM Dry Run Test".to_string(),
            scope: RegistryScope::Hkcu,
            template_mode: TemplateMode::NullFile,
            template_content: None,
            custom_template_source: None,
            template_filename: None,
            create_prog_id_if_missing: true,
            custom_prog_id: None,
            item_name: None,
            allow_overwrite: false,
        };
        let plan = build_add_plan(&cfg).expect("build_add_plan should succeed");
        assert!(!plan.operations.is_empty());
        let res = apply_plan(&plan, true, false).expect("dry-run should succeed");
        assert!(res.is_none());
        let ext_key = format!(r"{}\{ext}", RegistryScope::Hkcu.classes_subkey());
        assert!(!key_exists(RegistryScope::Hkcu, &ext_key));
    }

    #[cfg(windows)]
    #[test]
    fn live_hkcu_add_verify_toggle_remove_and_rollback() {
        let ext = ".enmm_selftest";
        let cfg = ExtensionConfig {
            extension: ext.to_string(),
            display_name: "ENMM SelfTest File".to_string(),
            scope: RegistryScope::Hkcu,
            template_mode: TemplateMode::FileName,
            template_content: Some("// ENMM template test\n".to_string()),
            custom_template_source: None,
            template_filename: Some("enmm_selftest_tpl.txt".to_string()),
            create_prog_id_if_missing: true,
            custom_prog_id: None,
            item_name: None,
            allow_overwrite: false,
        };

        let mut backup_ids = Vec::new();

        // 1. Add & verify
        let add_plan = build_add_plan(&cfg).expect("add plan");
        let add_backup = apply_plan(&add_plan, false, false)
            .expect("apply add plan")
            .expect("backup created");
        backup_ids.push(add_backup.id.clone());
        let verify = verify_plan(&add_plan);
        assert!(verify.passed, "verify_plan failed: {:?}", verify.checks);

        // 2. Scan finds it
        let entries = scan_all_entries().expect("scan");
        let found = entries
            .iter()
            .find(|e| e.extension == ext && e.scope == RegistryScope::Hkcu)
            .expect("entry should be discovered by scan")
            .clone();
        assert!(found.enabled);
        assert!(found.managed_by_app);
        assert_eq!(found.display_name, "ENMM SelfTest File");

        // 3. Disable & verify
        let disable_plan = build_toggle_plan(&found, false).expect("disable plan");
        let disable_backup = apply_plan(&disable_plan, false, false)
            .expect("apply disable")
            .expect("backup");
        backup_ids.push(disable_backup.id.clone());
        assert!(verify_plan(&disable_plan).passed);

        let entries = scan_all_entries().expect("scan disabled");
        let disabled_entry = entries
            .iter()
            .find(|e| e.extension == ext && e.scope == RegistryScope::Hkcu)
            .expect("disabled entry still tracked")
            .clone();
        assert!(!disabled_entry.enabled);
        assert_eq!(disabled_entry.health, RegistryHealth::Disabled);

        // 4. Re-enable & verify
        let enable_plan = build_toggle_plan(&disabled_entry, true).expect("enable plan");
        let enable_backup = apply_plan(&enable_plan, false, false)
            .expect("apply enable")
            .expect("backup");
        backup_ids.push(enable_backup.id.clone());
        assert!(verify_plan(&enable_plan).passed);

        // 5. Rollback initial add backup cleanly removes everything we created (keys + template file)
        rollback_backup(&add_backup).expect("rollback initial add");
        let ext_key = format!(r"{}\{ext}", RegistryScope::Hkcu.classes_subkey());
        let pid_key = format!(r"{}\ENMM.enmm_selftestfile", RegistryScope::Hkcu.classes_subkey());
        assert!(!key_exists(RegistryScope::Hkcu, &ext_key));
        assert!(!key_exists(RegistryScope::Hkcu, &pid_key));

        // Clean up temporary test backups
        for id in backup_ids {
            let _ = delete_backup(&id);
        }
    }
}
