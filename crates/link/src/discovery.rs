//! Finds PCs on the same local network, with mDNS.
//!
//! This only saves typing an address. Anyone on the network can claim to be any
//! PC here: the certificate and the code tell the truth later. Tailscale and
//! most VPNs do not carry mDNS.

use std::{
    collections::{BTreeMap, BTreeSet},
    net::{IpAddr, SocketAddr},
    time::Duration,
};

use mdns_sd::{IfKind, Receiver, ResolvedService, ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::Serialize;
use tokio::time::timeout;

use crate::{
    address::Address,
    identity::PeerId,
    network::{interfaces, is_useful},
    store::clean,
};

const SERVICE: &str = "_bakingcore._tcp.local.";
const ID: &str = "id";
const NAME: &str = "name";
const SEARCH: Duration = Duration::from_secs(3);

/// A PC seen on the local network. It may not be the one it claims to be.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Nearby {
    pub id: PeerId,
    pub name: String,
    /// Where to reach it, to give to [`Link::pair`](crate::Link::pair).
    pub addresses: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("PCs on this network cannot be found: {0}")]
pub struct DiscoveryError(#[from] mdns_sd::Error);

/// Looks for PCs until dropped.
pub struct Discovery {
    daemon: ServiceDaemon,
    events: Receiver<ServiceEvent>,
    own: PeerId,
    found: BTreeMap<String, Nearby>,
}

impl Discovery {
    pub(crate) fn start(own: PeerId) -> Result<Self, DiscoveryError> {
        let daemon = ServiceDaemon::new()?;
        let events = daemon.browse(SERVICE)?;
        Ok(Self {
            daemon,
            events,
            own,
            found: BTreeMap::new(),
        })
    }

    /// Waits for a change, then gives all the PCs seen at the moment. This PC is
    /// not among them. `None` if the search cannot go on.
    ///
    /// Safe to use in `select!`: nothing is lost if the wait is abandoned.
    pub async fn next(&mut self) -> Option<Vec<Nearby>> {
        loop {
            let changed = match self.events.recv_async().await.ok()? {
                ServiceEvent::ServiceResolved(service) => {
                    let nearby = read(&service).filter(|nearby| nearby.id != self.own);
                    nearby.is_some_and(|nearby| {
                        let before = self.found.insert(service.fullname, nearby.clone());
                        before != Some(nearby)
                    })
                }
                ServiceEvent::ServiceRemoved(_, name) => self.found.remove(&name).is_some(),
                _ => false,
            };
            if changed {
                return Some(self.found.values().cloned().collect());
            }
        }
    }
}

impl Drop for Discovery {
    fn drop(&mut self) {
        let _ = self.daemon.shutdown();
    }
}

fn read(service: &ResolvedService) -> Option<Nearby> {
    let text = |key| service.txt_properties.get_property_val_str(key);
    let addresses = service.addresses.iter().map(|ip| ip.to_ip_addr());
    // The ones that anybody can type come first.
    let addresses: BTreeSet<_> = addresses
        .filter(|ip| is_useful(ip) || ip.is_loopback())
        .collect();
    let address = |ip: IpAddr| {
        let host = ip.to_string();
        let port = service.port;
        Address { host, port }.to_string()
    };
    Some(Nearby {
        id: text(ID)?.parse().ok()?,
        name: clean(text(NAME)?),
        addresses: addresses.into_iter().map(address).collect(),
    })
}

/// Looks for a PC that may have moved to another address.
pub(crate) async fn find(own: &PeerId, peer: &PeerId) -> Option<Address> {
    let mut discovery = Discovery::start(own.clone()).ok()?;
    let search = async {
        loop {
            let nearby = discovery.next().await?;
            let found = nearby.into_iter().find(|nearby| nearby.id == *peer);
            let address = found.and_then(|found| found.addresses.first()?.parse().ok());
            if address.is_some() {
                return address;
            }
        }
    };
    timeout(SEARCH, search).await.ok()?
}

/// Makes this PC visible to the others until dropped.
pub(crate) struct Announcement {
    daemon: ServiceDaemon,
}

impl Announcement {
    /// Only speaks on the networks of these addresses. `None` if there is
    /// nobody to speak to.
    pub(crate) fn start(
        id: &PeerId,
        name: &str,
        addresses: &[SocketAddr],
    ) -> Result<Option<Self>, DiscoveryError> {
        let vpn: Vec<_> = interfaces()
            .into_iter()
            .filter(|interface| interface.tailscale)
            .flat_map(|interface| interface.addresses)
            .collect();
        let addresses: Vec<_> = addresses
            .iter()
            .filter(|address| !vpn.contains(&address.ip()))
            .collect();
        // They all have the same port, unless the system chose them for a test.
        let Some(port) = addresses.first().map(|address| address.port()) else {
            return Ok(None);
        };
        let ips: Vec<_> = addresses.iter().map(|address| address.ip()).collect();

        let daemon = ServiceDaemon::new()?;
        daemon.disable_interface(IfKind::All)?;
        let kinds: Vec<_> = ips.iter().copied().map(IfKind::Addr).collect();
        daemon.enable_interface(kinds)?;
        let short = &id.as_str()[..16];
        let host = format!("bakingcore-{short}.local.");
        let properties = [(ID, id.as_str()), (NAME, name)];
        let service = ServiceInfo::new(SERVICE, short, &host, &ips[..], port, &properties[..])?;
        daemon.register(service)?;
        Ok(Some(Self { daemon }))
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        // Says goodbye to the network too.
        let _ = self.daemon.shutdown();
    }
}
