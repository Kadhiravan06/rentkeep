//! Command-line interface for tenant-evidence.

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use tenant_evidence_core::{to_hex, Vault, VaultError};
use tenant_evidence_evidence::{verify_pack, EvidenceError};

#[derive(Parser)]
#[command(name = "tenant-evidence", version)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Verify the hash chain, payloads, columns and media of a vault file.
    VerifyVault {
        /// Path to the vault SQLite file.
        vault_path: PathBuf,
    },
    /// Verify an evidence pack directory offline.
    VerifyPack {
        /// Path to the evidence pack directory.
        pack_dir: PathBuf,
    },
}

fn main() {
    let cli = Cli::parse();
    match cli.command {
        Command::VerifyVault { vault_path } => match verify_vault(&vault_path) {
            Ok(code) => std::process::exit(code),
            Err(err) => {
                eprintln!("error: {err}");
                std::process::exit(2);
            }
        },
        Command::VerifyPack { pack_dir } => match verify_pack_command(&pack_dir) {
            Ok(code) => std::process::exit(code),
            Err(err) => {
                eprintln!("error: {err}");
                std::process::exit(2);
            }
        },
    }
}

fn verify_vault(path: &Path) -> Result<i32, VaultError> {
    if !path.is_file() {
        return Err(VaultError::Io(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            format!("vault not found: {}", path.display()),
        )));
    }
    let vault = Vault::open(path)?;
    let report = vault.verify()?;
    if report.ok {
        println!(
            "OK: {} entries, {} media checked, chain head {}",
            report.entries_checked,
            report.media_checked,
            to_hex(&report.chain_head)
        );
        Ok(0)
    } else {
        let failure = report
            .first_failure
            .as_ref()
            .expect("failed verification always has a failure reason");
        println!("FAIL at entry {}: {}", failure.seq, failure.reason);
        Ok(1)
    }
}

fn verify_pack_command(pack_dir: &Path) -> Result<i32, EvidenceError> {
    let report = verify_pack(pack_dir)?;
    if report.ok {
        println!(
            "OK: {} entries, {} media checked, chain head {}, manifest {}",
            report.entries_checked, report.media_checked, report.chain_head, report.manifest_sha256
        );
        Ok(0)
    } else {
        let failure = report
            .first_failure
            .as_ref()
            .expect("failed pack verification always has a failure reason");
        println!("FAIL at {failure}");
        Ok(1)
    }
}
