//! What the server is told through its environment.

use std::net::{IpAddr, Ipv4Addr, SocketAddr};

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
