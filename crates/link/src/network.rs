//! The networks of this PC, and the one where it waits for the others.

use std::net::{IpAddr, Ipv6Addr};

use if_addrs::get_if_addrs;
use serde::{Deserialize, Serialize};

use crate::address::DEFAULT_PORT;

/// A network card or a VPN, as shown to the user.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Interface {
    /// Name given by the system, such as `Ethernet` or `wlan0`.
    pub name: String,
    pub addresses: Vec<IpAddr>,
    pub tailscale: bool,
}

/// From which networks other PCs can reach this one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Network {
    All,
    /// Only through Tailscale, whatever its address.
    Tailscale,
    /// By the name of the [`Interface`], so that its address may change.
    Interface(String),
    Address(IpAddr),
}

/// Where this PC waits for the others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Listening {
    pub network: Network,
    /// Zero picks a free port.
    pub port: u16,
}

impl Listening {
    pub fn on(network: Network) -> Self {
        Self {
            network,
            port: DEFAULT_PORT,
        }
    }
}

/// The networks this PC is on at the moment.
pub fn interfaces() -> Vec<Interface> {
    let found = get_if_addrs().unwrap_or_else(|error| {
        tracing::warn!(%error, "the networks of this PC cannot be listed");
        Vec::new()
    });
    let mut interfaces: Vec<Interface> = Vec::new();
    for one in found {
        let address = one.ip();
        if !is_useful(&address) {
            continue;
        }
        let tailscale = is_tailscale(&one.name, &address);
        match interfaces.iter_mut().find(|known| known.name == one.name) {
            Some(known) => {
                known.addresses.push(address);
                known.tailscale |= tailscale;
            }
            None => interfaces.push(Interface {
                name: one.name,
                addresses: vec![address],
                tailscale,
            }),
        }
    }
    interfaces
}

/// Link-local IPv6 addresses mean nothing without the name of an interface.
pub(crate) fn is_useful(address: &IpAddr) -> bool {
    let link_local = match address {
        IpAddr::V4(address) => address.is_link_local(),
        IpAddr::V6(address) => address.is_unicast_link_local(),
    };
    !address.is_loopback() && !link_local
}

/// Tailscale gives each PC an address in this range of its own. Its IPv4 range
/// is shared with some internet providers, so it proves nothing.
fn is_tailscale(name: &str, address: &IpAddr) -> bool {
    const RANGE: [u16; 3] = [0xfd7a, 0x115c, 0xa1e0];
    let in_range = |address: &Ipv6Addr| address.segments()[..3] == RANGE;
    name.to_lowercase().contains("tailscale")
        || matches!(address, IpAddr::V6(address) if in_range(address))
}

impl Network {
    /// The addresses to listen on, at the moment.
    pub(crate) fn addresses(&self) -> Vec<IpAddr> {
        self.pick(interfaces())
    }

    fn pick(&self, interfaces: Vec<Interface>) -> Vec<IpAddr> {
        let wanted = |interface: &Interface| match self {
            Self::All => true,
            Self::Tailscale => interface.tailscale,
            Self::Interface(name) => interface.name == *name,
            Self::Address(_) => false,
        };
        if let Self::Address(address) = self {
            return vec![*address];
        }
        interfaces
            .into_iter()
            .filter(wanted)
            .flat_map(|interface| interface.addresses)
            .collect()
    }
}

/// Whether an address only means something on the network at home, where a PC
/// may get another one tomorrow.
pub(crate) fn is_home_address(host: &str) -> bool {
    matches!(host.parse(), Ok(IpAddr::V4(address)) if address.is_private() || address.is_loopback())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn interface(name: &str, addresses: &[&str]) -> Interface {
        let addresses: Vec<IpAddr> = addresses.iter().map(|a| a.parse().unwrap()).collect();
        Interface {
            name: name.into(),
            tailscale: addresses.iter().any(|a| is_tailscale(name, a)),
            addresses,
        }
    }

    #[test]
    fn listens_only_where_asked() {
        let all = || {
            vec![
                interface("eth0", &["192.168.1.5"]),
                interface("utun4", &["100.64.0.7", "fd7a:115c:a1e0::7"]),
            ]
        };
        let pick = |network: Network| -> Vec<String> {
            let addresses = network.pick(all());
            addresses.iter().map(ToString::to_string).collect()
        };
        let tailscale = ["100.64.0.7", "fd7a:115c:a1e0::7"];
        assert_eq!(pick(Network::Tailscale), tailscale);
        assert_eq!(pick(Network::Interface("utun4".into())), tailscale);
        assert_eq!(pick(Network::Interface("eth0".into())), ["192.168.1.5"]);
        assert_eq!(pick(Network::All).len(), 3);
        let one = Network::Address("127.0.0.1".parse().unwrap());
        assert_eq!(pick(one), ["127.0.0.1"]);
        assert!(pick(Network::Interface("gone".into())).is_empty());
    }

    #[test]
    fn knows_home_addresses() {
        assert!(is_home_address("192.168.1.5"));
        assert!(!is_home_address("100.64.0.7"));
        assert!(!is_home_address("studio"));
    }

    #[test]
    fn never_lists_this_pc_itself() {
        let addresses = Network::All.addresses();
        assert!(addresses.iter().all(is_useful));
    }
}
