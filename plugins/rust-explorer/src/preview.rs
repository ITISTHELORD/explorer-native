//! Picture preference shared with the desktop menu. File-list hover is handled in hover.rs.
use std::path::PathBuf;

/// The marker's presence turns the preview off.
pub fn off_marker() -> PathBuf {
    PathBuf::from(std::env::var_os("APPDATA").unwrap_or_default()).join(r"ExplorerNative\no-hover-preview")
}

