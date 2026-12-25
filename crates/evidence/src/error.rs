//! Error type shared by evidence pack manifest, PDF and pack operations.

use tenant_evidence_core::{CanonicalError, VaultError};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum EvidenceError {
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Vault(#[from] VaultError),
    #[error("canonical json error: {0}")]
    Canonical(#[from] CanonicalError),
    #[error("invalid export date: {0}")]
    InvalidExportDate(String),
    #[error("verification failed at entry {seq}: {reason}")]
    VerificationFailed { seq: i64, reason: String },
    #[error("export directory already exists: {0}")]
    ExportExists(String),
    #[error("invalid manifest: {0}")]
    InvalidManifest(String),
    #[error("not a directory: {0}")]
    NotADirectory(String),
    #[error("pdf error: {0}")]
    Pdf(String),
    #[error("written pack failed verification: {0}")]
    PackSelfCheck(String),
    #[error("json error: {0}")]
    Json(#[from] serde_json::Error),
}
