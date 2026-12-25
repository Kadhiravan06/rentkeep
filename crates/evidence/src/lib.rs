//! Evidence pack manifest, PDF rendering and verification for tenant-evidence.

pub mod error;
pub mod manifest;
pub mod pack;
pub mod pdf;

pub use error::EvidenceError;
pub use manifest::{
    build_manifest, is_lower_hex_32, manifest_bytes, parse_manifest, sha256_hex,
    validate_export_date, PackEntry, PackManifest, PackMedia, MANIFEST_FILE, MEDIA_DIR,
    PACK_FORMAT, PDF_FILE,
};
pub use pack::{
    pack_dir_name, verify_pack, write_pack, PackFailure, PackSummary, PackVerifyReport,
};
pub use pdf::{format_utc_ms, render_pack_pdf};
