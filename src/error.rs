use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Windows Registry error at '{path}' ({operation}): {message} (code {code})")]
    Registry {
        operation: &'static str,
        path: String,
        code: u32,
        message: String,
    },

    #[error("Administrator privileges required for {0}")]
    ElevationRequired(String),

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Serialization error: {0}")]
    Serde(#[from] serde_json::Error),

    #[error("Backup error: {0}")]
    Backup(String),

    #[error("Operation failed and was rolled back: {0}")]
    RolledBack(String),

    #[error("Explorer integration error: {0}")]
    Explorer(String),

    #[error("Profile error: {0}")]
    Profile(String),
}

pub type AppResult<T> = Result<T, AppError>;
