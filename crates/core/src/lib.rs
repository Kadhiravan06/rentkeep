//! Shared domain, hash chain, storage and verification for tenant-evidence.

pub mod canonical;
pub use canonical::{canonical_json, CanonicalError};
