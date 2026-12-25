//! App-level errors surfaced to the UI.

use tenant_evidence_core::VaultError;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error("no vault is open")]
    NoVaultOpen,
    #[error("verification failed at entry {seq}: {reason}; the vault is read-only")]
    ReadOnly { seq: i64, reason: String },
    #[error("{0}")]
    InvalidMedia(String),
    #[error(transparent)]
    Export(#[from] tenant_evidence_evidence::EvidenceError),
    #[error("archive error: {0}")]
    Archive(String),
    #[error("configuration error: {0}")]
    Config(String),
    #[error("{0}")]
    Mobile(String),
    #[error(transparent)]
    Io(#[from] std::io::Error),
}
