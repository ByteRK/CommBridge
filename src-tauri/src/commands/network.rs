//! Local network interface discovery for server bind-address pickers.

use std::net::IpAddr;

use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalAddress {
    pub address: String,
    /// Adapter name (for example `以太网` / `Wi-Fi`), or a generic label for the
    /// address chosen by the default route.
    pub interface: String,
}

#[tauri::command]
pub async fn list_local_addresses() -> Vec<LocalAddress> {
    tokio::task::spawn_blocking(list_local_addresses_blocking)
        .await
        .unwrap_or_default()
}

fn list_local_addresses_blocking() -> Vec<LocalAddress> {
    let mut found: Vec<LocalAddress> = Vec::new();
    if let Ok(primary) = local_ip_address::local_ip() {
        if let IpAddr::V4(ip) = primary {
            found.push(LocalAddress {
                address: ip.to_string(),
                interface: "默认网卡".to_string(),
            });
        }
    }
    if let Ok(interfaces) = local_ip_address::list_afinet_netifas() {
        let mut names = interfaces;
        names.sort_by(|left, right| left.0.cmp(&right.0));
        for (name, ip) in names {
            if !matches!(ip, IpAddr::V4(_)) || ip.is_loopback() || ip.is_unspecified() {
                continue;
            }
            // Link-local (169.254.x.x) adapters are usually inactive leftovers;
            // keep the picker focused on usable LAN addresses.
            if let IpAddr::V4(v4) = ip {
                if v4.is_link_local() {
                    continue;
                }
            }
            found.push(LocalAddress {
                address: ip.to_string(),
                interface: name,
            });
        }
    }
    // Deduplicate by address while keeping the first (default-route) label.
    let mut unique: Vec<LocalAddress> = Vec::new();
    for address in found {
        if !unique.iter().any(|item| item.address == address.address) {
            unique.push(address);
        }
    }
    unique
}
