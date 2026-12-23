//! Command-line interface for tenant-evidence.

use clap::{Parser, Subcommand};
use std::path::Path;
use tenant_evidence_core::{to_hex, Vault, VaultError};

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
        vault_path: std::path::PathBuf,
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
