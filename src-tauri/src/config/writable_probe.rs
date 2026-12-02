//! Shared writability probe for the portable config directory.

use std::fs;
use std::path::Path;

const WRITE_PROBE_NAME: &str = ".commbridge.write-probe";

pub fn probe_writable(directory: &Path) -> bool {
    if fs::create_dir_all(directory).is_err() {
        return false;
    }
    let probe = directory.join(WRITE_PROBE_NAME);
    match fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}
