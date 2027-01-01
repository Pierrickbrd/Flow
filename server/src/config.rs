//! What the server is told through its environment.

use std::{
    ffi::OsString,
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
};

pub const DEFAULT_PORT: u16 = 8482;

/// Takes the lookup as an argument: a test hands it a map, `main` the process environment.
///
/// Loopback unless `FLOW_HOST` says otherwise: the server has no access control yet, and must
/// not be on the network by default.
pub fn address(lookup: impl Fn(&str) -> Option<String>) -> Result<SocketAddr, String> {
    let host = match lookup("FLOW_HOST") {
        Some(text) => text
            .parse::<IpAddr>()
            .map_err(|_| format!("FLOW_HOST is not an IP address: {text}"))?,
        None => IpAddr::V4(Ipv4Addr::LOCALHOST),
    };
    let port = match lookup("FLOW_PORT") {
        Some(text) => text
            .parse::<u16>()
            .ok()
            .filter(|port| *port != 0)
            .ok_or_else(|| format!("FLOW_PORT is not a port: {text}"))?,
        None => DEFAULT_PORT,
    };
    Ok(SocketAddr::new(host, port))
}

/// The folder of videos, `FLOW_MEDIA`.
pub fn media(lookup: impl Fn(&str) -> Option<OsString>) -> Result<Option<PathBuf>, String> {
    folder("FLOW_MEDIA", lookup)
}

/// The folder of what the server keeps, `FLOW_DATA`. No default: progress written in a folder
/// nobody chose would seem lost at the next start from elsewhere.
pub fn data(lookup: impl Fn(&str) -> Option<OsString>) -> Result<PathBuf, String> {
    folder("FLOW_DATA", lookup)?.ok_or_else(|| "FLOW_DATA names no folder to keep data in".into())
}

/// Absolute, so that it does not depend on where the server was started from.
fn folder(
    name: &str,
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Result<Option<PathBuf>, String> {
    let Some(path) = lookup(name).map(PathBuf::from) else {
        return Ok(None);
    };
    if path.is_absolute() {
        Ok(Some(path))
    } else {
        Err(format!(
            "{name} is not an absolute path: {}",
            path.display()
        ))
    }
}
