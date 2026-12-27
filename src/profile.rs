use crate::error::{AppError, AppResult};
use crate::model::{
    ExtensionConfig, ExtensionEntry, ExtensionProfile, RegistryScope, TemplateMode,
};
use crate::validation::{normalize_and_validate_extension, validate_display_name, validate_prog_id, validate_template_filename};
use chrono::Utc;
use std::fs;
use std::path::Path;

pub const PROFILE_SCHEMA_VERSION: u32 = 1;

/// Exports selected (or all) `ExtensionEntry` items as a portable JSON profile.
pub fn entries_to_profile(
    name: impl Into<String>,
    description: impl Into<String>,
    default_scope: RegistryScope,
    entries: &[&ExtensionEntry],
) -> ExtensionProfile {
    let configs = entries
        .iter()
        .map(|e| {
            let (template_mode, custom_template_source, template_filename, template_content) =
                match e.template_mode {
                    TemplateMode::FileName => {
                        let path = Path::new(&e.template_value);
                        let filename = path
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|s| s.to_string());
                        let content = if path.is_file() {
                            fs::read_to_string(path).ok()
                        } else {
                            None
                        };
                        let source = if path.is_absolute() && path.is_file() {
                            Some(e.template_value.clone())
                        } else {
                            None
                        };
                        (TemplateMode::FileName, source, filename, content)
                    }
                    other => (other, None, None, None),
                };

            ExtensionConfig {
                extension: e.extension.clone(),
                display_name: e.display_name.clone(),
                scope: e.scope,
                template_mode,
                template_content,
                custom_template_source,
                template_filename,
                create_prog_id_if_missing: true,
                custom_prog_id: e
                    .prog_id
                    .as_ref()
                    .filter(|p| p.starts_with(crate::model::PROGID_PREFIX))
                    .cloned(),
                item_name: e.item_name.clone(),
                allow_overwrite: false,
            }
        })
        .collect();

    ExtensionProfile {
        schema_version: PROFILE_SCHEMA_VERSION,
        name: name.into(),
        description: description.into(),
        exported_at: Utc::now(),
        default_scope,
        entries: configs,
    }
}

pub fn save_profile(path: &Path, profile: &ExtensionProfile) -> AppResult<()> {
    let json = serde_json::to_string_pretty(profile)?;
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, json)?;
    Ok(())
}

pub fn load_profile(path: &Path) -> AppResult<ExtensionProfile> {
    let text = fs::read_to_string(path)?;
    let mut profile: ExtensionProfile = serde_json::from_str(&text)
        .map_err(|e| AppError::Profile(format!("Invalid profile JSON: {e}")))?;

    if profile.schema_version == 0 || profile.schema_version > PROFILE_SCHEMA_VERSION {
        return Err(AppError::Profile(format!(
            "Unsupported profile schema version {} (supported: 1..={}).",
            profile.schema_version, PROFILE_SCHEMA_VERSION
        )));
    }

    // Validate and normalize every entry in the profile before allowing import
    for cfg in &mut profile.entries {
        cfg.extension = normalize_and_validate_extension(&cfg.extension)?;
        cfg.display_name = validate_display_name(&cfg.display_name)?;
        if let Some(ref pid) = cfg.custom_prog_id {
            if !pid.trim().is_empty() {
                cfg.custom_prog_id = Some(validate_prog_id(pid)?);
            } else {
                cfg.custom_prog_id = None;
            }
        }
        if let Some(ref fname) = cfg.template_filename {
            if !fname.trim().is_empty() {
                cfg.template_filename = Some(validate_template_filename(fname)?);
            } else {
                cfg.template_filename = None;
            }
        }
    }

    Ok(profile)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{RegValueData, RegistryHealth};
    use std::collections::BTreeMap;

    #[test]
    fn roundtrip_profile_serialization() {
        let entry = ExtensionEntry {
            extension: ".rs".to_string(),
            display_name: "Rust Source File".to_string(),
            scope: RegistryScope::Hkcu,
            shell_new_key_path: r"Software\Classes\.rs\ShellNew".to_string(),
            enabled: true,
            managed_by_app: true,
            template_mode: TemplateMode::NullFile,
            template_value: String::new(),
            prog_id: Some("ENMM.rsfile".to_string()),
            prog_id_source: Some(RegistryScope::Hkcu),
            under_prog_id_subkey: false,
            values: BTreeMap::from([("NullFile".to_string(), RegValueData::Sz(String::new()))]),
            health: RegistryHealth::Healthy,
            notes: Vec::new(),
            duplicate_in_other_scope: false,
            item_name: None,
        };
        let profile = entries_to_profile("Rust Dev", "Sample profile", RegistryScope::Hkcu, &[&entry]);
        let json = serde_json::to_string_pretty(&profile).unwrap();
        let parsed: ExtensionProfile = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.entries.len(), 1);
        assert_eq!(parsed.entries[0].extension, ".rs");
    }
}
