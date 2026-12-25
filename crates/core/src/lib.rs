//! Shared domain, hash chain, storage and verification for tenant-evidence.

pub mod canonical;
pub mod chain;
pub mod exif;
pub mod model;
pub mod reminder;
pub mod search;
pub mod store;
pub mod verify;

pub use canonical::{canonical_json, CanonicalError};
pub use chain::{
    detect_image_mime, entry_hash, from_hex_32, prepare_entry, to_hex, validate_payload_shape,
    PayloadShapeError, PreparedEntry, ENTRY_SCHEMA, GENESIS_PREV_HASH,
};
pub use exif::read_exif_captured_at;
pub use model::{
    AddMedia, ChainError, Entry, EntryKind, MediaRef, NewEntry, Reminder, Room, VaultError,
    VerificationReport, VerifyFailure,
};
pub use store::Vault;
