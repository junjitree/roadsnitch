//! Session keys saved per dash, so later connections reuse the key the TFT
//! holds in its single slot instead of needing a reset.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use bluer::Address;
use roadsnitch_proto::security::SessionKey;

use crate::Result;

/// Keys are secrets: readable by the owner only.
const KEY_FILE_MODE: u32 = 0o600;

fn dir() -> Result<PathBuf> {
    let base = match std::env::var_os("XDG_STATE_HOME") {
        Some(d) if !d.is_empty() => PathBuf::from(d),
        _ => {
            let home = std::env::var_os("HOME").ok_or("HOME is not set")?;
            PathBuf::from(home).join(".local/state")
        }
    };
    Ok(base.join("roadsnitch/keys"))
}

/// One file per dash. `Address` only displays as hex pairs and colons, so
/// the name cannot escape the directory.
fn path(addr: Address) -> Result<PathBuf> {
    Ok(dir()?.join(format!("{}.key", addr.to_string().replace(':', "-"))))
}

pub fn save(addr: Address, key: &SessionKey) -> Result<PathBuf> {
    let path = path(addr)?;
    save_to(&path, key)?;
    Ok(path)
}

pub fn load(addr: Address) -> Result<Option<SessionKey>> {
    load_from(&path(addr)?)
}

/// Where the simulator keeps the key it issued, as the TFT keeps its slot.
/// The file has the name the simulator had first, so a pairing stays.
pub fn simulator_path() -> Result<PathBuf> {
    Ok(dir()?.join("fake-dash.key"))
}

pub fn save_to(path: &Path, key: &SessionKey) -> Result<()> {
    fs::create_dir_all(path.parent().ok_or("key path has no parent")?)?;
    let hex: String = key.0.iter().map(|b| format!("{b:02x}")).collect();
    let mut file = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(KEY_FILE_MODE)
        .open(path)?;
    writeln!(file, "{hex}")?;
    Ok(())
}

pub fn load_from(path: &Path) -> Result<Option<SessionKey>> {
    let text = match fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let hex = text.trim();
    let mut key = [0u8; 16];
    if hex.len() != key.len() * 2 || !hex.is_ascii() {
        return Err(format!("{} is not a 16-byte hex key", path.display()).into());
    }
    for (i, byte) in key.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16)?;
    }
    Ok(Some(SessionKey(key)))
}
