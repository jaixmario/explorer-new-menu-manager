use crate::error::{AppError, AppResult};
use crate::model::{ExtensionEntry, RegistryScope};

/// Reserved Windows device names that must never be used as extensions or filenames.
const RESERVED_NAMES: &[&str] = &[
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// Extensions that can severely break Windows shell behavior if recklessly modified.
const PROTECTED_SYSTEM_EXTENSIONS: &[&str] = &[".exe", ".dll", ".sys", ".lnk", ".url", ".msi"];

/// Validates and normalizes a file extension (e.g. `"py"` or `".PY"` -> `".py"`).
pub fn normalize_and_validate_extension(raw: &str) -> AppResult<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(
            "Extension cannot be empty.".to_string(),
        ));
    }

    let with_dot = if trimmed.starts_with('.') {
        trimmed.to_lowercase()
    } else {
        format!(".{}", trimmed.to_lowercase())
    };

    if with_dot.len() < 2 {
        return Err(AppError::Validation(
            "Extension must include at least one character after '.'.".to_string(),
        ));
    }

    if with_dot.len() > 32 {
        return Err(AppError::Validation(
            "Extension is too long (maximum 32 characters including '.').".to_string(),
        ));
    }

    let body = &with_dot[1..];

    // Prevent registry path traversal or nested subkeys
    if body.contains('\\')
        || body.contains('/')
        || body.contains("..")
        || body.contains('.')
        || body.contains('\0')
    {
        return Err(AppError::Validation(
            "Extension must be a single extension without path separators or extra dots."
                .to_string(),
        ));
    }

    // Disallow characters invalid in Windows filenames or risky in registry key names
    if !body
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '+')
    {
        return Err(AppError::Validation(
            "Extension may only contain ASCII letters, digits, '_', '-', or '+'.".to_string(),
        ));
    }

    if RESERVED_NAMES.contains(&body) {
        return Err(AppError::Validation(format!(
            "'{with_dot}' uses a reserved Windows device name."
        )));
    }

    Ok(with_dot)
}

/// Returns true if the extension is a sensitive executable/system extension that warrants an extra warning.
pub fn is_protected_system_extension(ext: &str) -> bool {
    let lower = ext.trim().to_lowercase();
    PROTECTED_SYSTEM_EXTENSIONS.contains(&lower.as_str())
}

/// Validates a Windows ProgId string (no path separators, control chars, or wildcards).
pub fn validate_prog_id(prog_id: &str) -> AppResult<String> {
    let trimmed = prog_id.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation("ProgId cannot be empty.".to_string()));
    }
    if trimmed.len() > 64 {
        return Err(AppError::Validation(
            "ProgId must be 64 characters or fewer.".to_string(),
        ));
    }
    if trimmed.contains('\\')
        || trimmed.contains('/')
        || trimmed.contains("..")
        || trimmed.contains('\0')
        || trimmed.starts_with('.')
    {
        return Err(AppError::Validation(
            "ProgId contains invalid characters or path separators.".to_string(),
        ));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '_' || c == '-')
    {
        return Err(AppError::Validation(
            "ProgId may only contain ASCII letters, digits, '.', '_', or '-'.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Validates a template filename (bare filename only, no directory traversal).
pub fn validate_template_filename(filename: &str) -> AppResult<String> {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(
            "Template filename cannot be empty.".to_string(),
        ));
    }
    if trimmed.contains('\\') || trimmed.contains('/') || trimmed.contains("..") {
        return Err(AppError::Validation(
            "Template filename must be a plain file name without directory separators.".to_string(),
        ));
    }
    const BAD_CHARS: &[char] = &['<', '>', ':', '"', '|', '?', '*'];
    if trimmed.chars().any(|c| c.is_control() || BAD_CHARS.contains(&c)) {
        return Err(AppError::Validation(
            "Template filename contains invalid Windows filename characters.".to_string(),
        ));
    }
    if let Some((stem, _)) = trimmed.split_once('.') {
        if RESERVED_NAMES.contains(&stem.to_lowercase().as_str()) {
            return Err(AppError::Validation(format!(
                "Template filename '{trimmed}' uses a reserved Windows name."
            )));
        }
    } else if RESERVED_NAMES.contains(&trimmed.to_lowercase().as_str()) {
        return Err(AppError::Validation(format!(
            "Template filename '{trimmed}' uses a reserved Windows name."
        )));
    }
    Ok(trimmed.to_string())
}

/// Validates a display name shown in File Explorer's New context menu.
pub fn validate_display_name(name: &str) -> AppResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::Validation(
            "Display name cannot be empty.".to_string(),
        ));
    }
    if trimmed.len() > 128 {
        return Err(AppError::Validation(
            "Display name must be 128 characters or fewer.".to_string(),
        ));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(AppError::Validation(
            "Display name cannot contain control characters.".to_string(),
        ));
    }
    Ok(trimmed.to_string())
}

/// Generates a clean default ProgId owned by Explorer New Menu Manager (e.g. `.py` -> `ENMM.pyfile`).
pub fn default_prog_id_for_extension(ext: &str) -> String {
    let body: String = ext
        .trim_start_matches('.')
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    format!("{}{}file", crate::model::PROGID_PREFIX, body)
}

/// Detects whether an extension already exists in the given scope or the opposite scope.
pub fn find_duplicates<'a>(
    entries: &'a [ExtensionEntry],
    ext: &str,
    scope: RegistryScope,
) -> (Vec<&'a ExtensionEntry>, Vec<&'a ExtensionEntry>) {
    let normalized = ext.trim().to_lowercase();
    let normalized = if normalized.starts_with('.') {
        normalized
    } else {
        format!(".{normalized}")
    };

    let same_scope: Vec<&ExtensionEntry> = entries
        .iter()
        .filter(|e| e.extension.eq_ignore_ascii_case(&normalized) && e.scope == scope)
        .collect();
    let other_scope: Vec<&ExtensionEntry> = entries
        .iter()
        .filter(|e| e.extension.eq_ignore_ascii_case(&normalized) && e.scope != scope)
        .collect();
    (same_scope, other_scope)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_valid_extensions() {
        assert_eq!(normalize_and_validate_extension("PY").unwrap(), ".py");
        assert_eq!(normalize_and_validate_extension(" .rs ").unwrap(), ".rs");
        assert_eq!(normalize_and_validate_extension(".c++").unwrap(), ".c++");
        assert_eq!(normalize_and_validate_extension("ps1").unwrap(), ".ps1");
        assert_eq!(
            normalize_and_validate_extension(".my-ext_1").unwrap(),
            ".my-ext_1"
        );
    }

    #[test]
    fn rejects_invalid_extensions() {
        assert!(normalize_and_validate_extension("").is_err());
        assert!(normalize_and_validate_extension(".").is_err());
        assert!(normalize_and_validate_extension("../evil").is_err());
        assert!(normalize_and_validate_extension(".a\\b").is_err());
        assert!(normalize_and_validate_extension(".a/b").is_err());
        assert!(normalize_and_validate_extension(".a.b").is_err());
        assert!(normalize_and_validate_extension(".con").is_err());
        assert!(normalize_and_validate_extension("nul").is_err());
        assert!(normalize_and_validate_extension(".bad*ext").is_err());
        assert!(normalize_and_validate_extension(".has space").is_err());
        assert!(normalize_and_validate_extension(&format!(".{}", "a".repeat(35))).is_err());
    }

    #[test]
    fn validates_prog_ids_and_filenames() {
        assert_eq!(validate_prog_id("ENMM.pyfile").unwrap(), "ENMM.pyfile");
        assert!(validate_prog_id("Bad\\ProgId").is_err());
        assert!(validate_prog_id(".leadingdot").is_err());

        assert_eq!(
            validate_template_filename("template.py").unwrap(),
            "template.py"
        );
        assert!(validate_template_filename("..\\evil.py").is_err());
        assert!(validate_template_filename("dir/file.py").is_err());
        assert!(validate_template_filename("CON.txt").is_err());
    }

    #[test]
    fn flags_protected_extensions() {
        assert!(is_protected_system_extension(".exe"));
        assert!(is_protected_system_extension(".DLL"));
        assert!(!is_protected_system_extension(".rs"));
    }
}
