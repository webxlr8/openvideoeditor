//! Signs a model catalog for release (extend-ai-generation-actions task 1.4): checks it the way the app does, signs
//! its exact bytes with the ed25519 key in `OVE_CATALOG_SIGNING_KEY` (the 32-byte seed in base64, from a CI secret),
//! verifies the signature with the matching public key, and writes `<out>/catalog.json` and `<out>/catalog.json.sig`.
//!
//! `ove-catalog-sign <catalog.json> <out dir>`. Prints the public key, which the app must trust for the catalog to be
//! used. Exits with 2 when the key is missing, 1 when the catalog or the key is not usable.

use std::path::PathBuf;
use std::process::ExitCode;

use ove_generate::catalog::{Catalog, remote};

/// The environment variable that holds the signing key.
const KEY_VAR: &str = "OVE_CATALOG_SIGNING_KEY";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [input, out] = args.as_slice() else {
        eprintln!("usage: ove-catalog-sign <catalog.json> <out dir>");
        return ExitCode::from(1);
    };
    let Some(seed) = std::env::var(KEY_VAR).ok().filter(|k| !k.trim().is_empty()) else {
        eprintln!("{KEY_VAR} is not set; nothing was signed");
        return ExitCode::from(2);
    };
    match sign(&PathBuf::from(input), &PathBuf::from(out), &seed) {
        Ok(public) => {
            println!("signed {input}; public key {public}");
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::from(1)
        }
    }
}

fn sign(input: &std::path::Path, out: &std::path::Path, seed: &str) -> Result<String, String> {
    let bytes = std::fs::read(input).map_err(|e| format!("{}: {e}", input.display()))?;
    let (_, warnings) = Catalog::parse(&bytes)?;
    if !warnings.is_empty() {
        return Err(format!("the catalog has entries the app would leave out:\n{}", warnings.join("\n")));
    }
    let (sig, public) = remote::sign(&bytes, seed)?;
    remote::accept(&bytes, &sig, std::slice::from_ref(&public))?;
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    std::fs::write(out.join("catalog.json"), &bytes).map_err(|e| e.to_string())?;
    std::fs::write(out.join("catalog.json.sig"), &sig).map_err(|e| e.to_string())?;
    Ok(public)
}
