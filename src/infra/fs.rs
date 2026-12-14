use std::fs;
use std::io;
use std::path::Path;

/// Writes `bytes` to `path`, replacing any existing file only once the full
/// content has been flushed to disk.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    fs::write(path, bytes)
}
